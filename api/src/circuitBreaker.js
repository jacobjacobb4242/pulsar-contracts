/**
 * Circuit breaker for outbound Soroban RPC calls.
 *
 * Node.js equivalent of `services/circuit-breaker-service`: the circuit opens
 * after `failureThreshold` consecutive failures, rejects calls immediately
 * while open, and lets a limited number of probes through once
 * `recoveryTimeoutMs` has elapsed.
 */
export const CircuitState = Object.freeze({
  CLOSED: "closed",
  OPEN: "open",
  HALF_OPEN: "half_open",
});

export class CircuitOpenError extends Error {
  constructor(retryAfterSeconds) {
    super("Soroban RPC is temporarily unavailable, please retry later");
    this.name = "CircuitOpenError";
    this.code = "ServiceUnavailable";
    this.status = 503;
    this.retryAfter = retryAfterSeconds;
  }
}

export class CircuitBreaker {
  constructor({
    name = "circuit",
    failureThreshold = 5,
    recoveryTimeoutMs = 30_000,
    maxHalfOpenAttempts = 1,
    callTimeoutMs = 10_000,
    isFailure = () => true,
    logger = console,
    now = Date.now,
  } = {}) {
    Object.assign(this, {
      name, failureThreshold, recoveryTimeoutMs, maxHalfOpenAttempts,
      callTimeoutMs, isFailure, logger, now,
    });
    this.state = CircuitState.CLOSED;
    this.failureCount = 0;
    this.openedAt = 0;
    this.halfOpenInFlight = 0;
    // Bumped on every transition so late results from an earlier state are ignored.
    this.generation = 0;
  }

  /** Run `operation` through the breaker, or throw CircuitOpenError. */
  async execute(operation) {
    if (this.state === CircuitState.OPEN && this.now() - this.openedAt >= this.recoveryTimeoutMs) {
      this.#transition(CircuitState.HALF_OPEN);
    }
    if (
      this.state === CircuitState.OPEN ||
      (this.state === CircuitState.HALF_OPEN && this.halfOpenInFlight >= this.maxHalfOpenAttempts)
    ) {
      throw new CircuitOpenError(this.#retryAfterSeconds());
    }

    const generation = this.generation;
    if (this.state === CircuitState.HALF_OPEN) this.halfOpenInFlight += 1;

    try {
      const result = await this.#withTimeout(operation);
      this.#onSuccess(generation);
      return result;
    } catch (err) {
      // An application-level rejection still proves the RPC is reachable.
      if (this.isFailure(err)) this.#onFailure(generation);
      else this.#onSuccess(generation);
      throw err;
    }
  }

  #onSuccess(generation) {
    if (generation !== this.generation) return;
    this.failureCount = 0;
    if (this.state === CircuitState.HALF_OPEN) this.#transition(CircuitState.CLOSED);
  }

  #onFailure(generation) {
    if (generation !== this.generation) return;
    this.failureCount += 1;
    if (this.state === CircuitState.HALF_OPEN || this.failureCount >= this.failureThreshold) {
      this.openedAt = this.now();
      this.#transition(CircuitState.OPEN);
    }
  }

  #transition(to) {
    const from = this.state;
    this.state = to;
    this.generation += 1;
    this.halfOpenInFlight = 0;
    this.logger.warn(JSON.stringify({
      level: "warn",
      message: "Circuit breaker state transition",
      circuit: this.name,
      from,
      to,
      failureCount: this.failureCount,
    }));
  }

  #retryAfterSeconds() {
    const remaining = this.openedAt + this.recoveryTimeoutMs - this.now();
    return Math.max(1, Math.ceil(remaining / 1000));
  }

  async #withTimeout(operation) {
    let timer;
    const timeout = new Promise((_, reject) => {
      timer = setTimeout(
        () => reject(new Error(`${this.name} call timed out after ${this.callTimeoutMs}ms`)),
        this.callTimeoutMs
      );
    });
    try {
      return await Promise.race([operation(), timeout]);
    } finally {
      clearTimeout(timer);
    }
  }
}
