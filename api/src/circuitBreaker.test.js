import { describe, it, before, after, mock } from "node:test";
import assert from "node:assert/strict";
import { Keypair, SorobanRpc, StrKey } from "@stellar/stellar-sdk";
import { CircuitBreaker, CircuitOpenError, CircuitState } from "./circuitBreaker.js";

const fail = async () => { throw new Error("network down"); };
const ok = async () => "ok";

function makeBreaker(options = {}) {
  const clock = { now: 0 };
  const logs = [];
  const breaker = new CircuitBreaker({
    failureThreshold: 2,
    recoveryTimeoutMs: 1000,
    logger: { warn: (line) => logs.push(JSON.parse(line)) },
    now: () => clock.now,
    ...options,
  });
  return { breaker, clock, logs };
}

async function open(breaker) {
  await assert.rejects(breaker.execute(fail), /network down/);
  await assert.rejects(breaker.execute(fail), /network down/);
  assert.equal(breaker.state, CircuitState.OPEN);
}

describe("CircuitBreaker", () => {
  it("fails fast while open without running the operation", async () => {
    const { breaker } = makeBreaker();
    await open(breaker);
    const operation = mock.fn(ok);
    await assert.rejects(breaker.execute(operation), CircuitOpenError);
    assert.equal(operation.mock.callCount(), 0);
  });

  it("closes after a successful probe and logs every transition", async () => {
    const { breaker, clock, logs } = makeBreaker();
    await open(breaker);
    clock.now = 1000;
    assert.equal(await breaker.execute(ok), "ok");
    assert.deepEqual(logs.map((l) => [l.from, l.to]), [
      ["closed", "open"], ["open", "half_open"], ["half_open", "closed"],
    ]);
  });

  it("reopens when the probe fails and allows only one probe at a time", async () => {
    const { breaker, clock } = makeBreaker();
    await open(breaker);
    clock.now = 1000;
    const probe = breaker.execute(fail);
    await assert.rejects(breaker.execute(ok), CircuitOpenError);
    await assert.rejects(probe, /network down/);
    assert.equal(breaker.state, CircuitState.OPEN);
  });

  it("does not count errors that isFailure rejects", async () => {
    const { breaker } = makeBreaker({ isFailure: () => false });
    for (let i = 0; i < 5; i++) await assert.rejects(breaker.execute(fail));
    assert.equal(breaker.state, CircuitState.CLOSED);
  });

  it("counts a hung call as a failure", async () => {
    const { breaker } = makeBreaker({ failureThreshold: 1, callTimeoutMs: 10 });
    await assert.rejects(breaker.execute(() => new Promise(() => {})), /timed out/);
    assert.equal(breaker.state, CircuitState.OPEN);
  });
});

describe("API with the Soroban RPC down", () => {
  let server, base, rpcCall;
  const address = Keypair.random().publicKey();

  before(async () => {
    process.env.CONTRACT_ID = StrKey.encodeContract(Buffer.alloc(32));
    process.env.RPC_CIRCUIT_FAILURE_THRESHOLD = "2";
    process.env.AUDIT_LOG_PATH = "/dev/null";
    mock.method(console, "warn", () => {});
    mock.method(console, "error", () => {});
    rpcCall = mock.method(SorobanRpc.Server.prototype, "getAccount", fail);
    const { createApp } = await import("./app.js");
    server = createApp().listen(0);
    await new Promise((resolve) => server.once("listening", resolve));
    base = `http://127.0.0.1:${server.address().port}`;
  });

  after(() => {
    server?.close();
    mock.restoreAll();
  });

  const circuit = async () => (await (await fetch(`${base}/health`)).json()).circuit.sorobanRpc;

  it("returns 503 without calling the RPC once the circuit opens", async () => {
    assert.equal(await circuit(), "closed");
    const url = `${base}/api/merchants/${address}`;
    assert.equal((await fetch(url)).status, 500);
    assert.equal((await fetch(url)).status, 500);
    assert.equal(await circuit(), "open");

    const callsBefore = rpcCall.mock.callCount();
    for (const u of [url, `${base}/api/payments/1?caller=${address}`, `${base}/api/payments?merchant=${address}`]) {
      const res = await fetch(u);
      assert.equal(res.status, 503);
      assert.ok(Number(res.headers.get("retry-after")) > 0);
      assert.equal((await res.json()).error.code, "ServiceUnavailable");
    }
    assert.equal(rpcCall.mock.callCount(), callsBefore);
  });
});
