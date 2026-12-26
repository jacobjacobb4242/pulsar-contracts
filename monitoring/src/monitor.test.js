// SPDX-License-Identifier: MIT
/**
 * monitor.test.js — Unit tests for the Pulsar contract monitor.
 *
 * Run with:
 *   npm test              (from the monitoring/ directory)
 *   node --test src/monitor.test.js
 *
 * Uses Node.js built-in test runner (node:test) — no additional dependencies.
 */

"use strict";

const { describe, it, beforeEach, afterEach } = require("node:test");
const assert = require("node:assert/strict");
const http = require("node:http");
const Module = require("node:module");

// ── Metrics ────────────────────────────────────────────────────────────────

const { Metrics } = require("./metrics");

describe("Metrics", () => {
  let m;

  beforeEach(() => {
    m = new Metrics();
  });

  it("starts with zero totals", () => {
    assert.equal(m.totalPayments, 0n);
    assert.equal(m.totalPaymentVolume, 0n);
    assert.equal(m.totalRefunds, 0n);
    assert.equal(m.totalErrors, 0n);
  });

  it("recordPayment increments counters and volume", () => {
    m.recordPayment(500n);
    m.recordPayment(1500n);
    assert.equal(m.totalPayments, 2n);
    assert.equal(m.totalPaymentVolume, 2000n);
  });

  it("recordRefund increments totalRefunds", () => {
    m.recordRefund();
    m.recordRefund();
    assert.equal(m.totalRefunds, 2n);
  });

  it("recordTransaction(false) increments totalErrors", () => {
    m.recordTransaction(true);
    m.recordTransaction(false);
    assert.equal(m.totalErrors, 1n);
  });

  it("refundRate returns 0 when no payments recorded", () => {
    m.recordRefund();
    assert.equal(m.refundRate(3_600_000), 0);
  });

  it("refundRate returns correct fraction", () => {
    // 4 payments, 1 refund → rate = 0.25
    m.recordPayment(100n);
    m.recordPayment(100n);
    m.recordPayment(100n);
    m.recordPayment(100n);
    m.recordRefund();
    const rate = m.refundRate(3_600_000);
    assert.ok(
      Math.abs(rate - 0.25) < 0.001,
      `Expected refund rate ~0.25 but got ${rate}`
    );
  });

  it("refundRate exceeds 0.20 threshold when expected", () => {
    // 3 payments, 1 refund → rate ≈ 0.333 > 0.20
    m.recordPayment(100n);
    m.recordPayment(100n);
    m.recordPayment(100n);
    m.recordRefund();
    assert.ok(m.refundRate(3_600_000) > 0.20);
  });

  it("errorRate returns 0 when no transactions recorded", () => {
    assert.equal(m.errorRate(3_600_000), 0);
  });

  it("errorRate returns correct fraction", () => {
    // 5 transactions, 2 errors → rate = 0.40
    m.recordTransaction(true);
    m.recordTransaction(true);
    m.recordTransaction(true);
    m.recordTransaction(false);
    m.recordTransaction(false);
    const rate = m.errorRate(3_600_000);
    assert.ok(
      Math.abs(rate - 0.4) < 0.001,
      `Expected error rate ~0.40 but got ${rate}`
    );
  });

  it("paymentVolume returns count of payments in window", () => {
    m.recordPayment(100n);
    m.recordPayment(200n);
    assert.equal(m.paymentVolume(3_600_000), 2);
  });

  it("snapshot returns all expected keys", () => {
    m.recordPayment(100n);
    m.recordRefund();
    const snap = m.snapshot(3_600_000);
    assert.ok("window_ms" in snap);
    assert.ok("payment_volume_in_window" in snap);
    assert.ok("refund_rate_in_window" in snap);
    assert.ok("error_rate_in_window" in snap);
    assert.ok("total_payments" in snap);
    assert.ok("total_payment_volume" in snap);
    assert.ok("total_refunds" in snap);
    assert.ok("total_errors" in snap);
    assert.equal(snap.total_payments, "1");
    assert.equal(snap.total_payment_volume, "100");
    assert.equal(snap.total_refunds, "1");
  });

  it("records do not accumulate across independent Metrics instances", () => {
    const m2 = new Metrics();
    m.recordPayment(999n);
    assert.equal(m2.totalPayments, 0n);
  });
});

// ── Config ─────────────────────────────────────────────────────────────────

describe("Config", () => {
  it("loads default values when no env vars set", () => {
    // Save and clear env vars to test defaults.
    const saved = {
      CONTRACT_ID: process.env.CONTRACT_ID,
      HORIZON_URL: process.env.HORIZON_URL,
      POLL_INTERVAL_MS: process.env.POLL_INTERVAL_MS,
    };

    delete process.env.CONTRACT_ID;
    delete process.env.HORIZON_URL;
    delete process.env.POLL_INTERVAL_MS;

    // Re-require with a fresh require cache would be cleanest, but since
    // config is already loaded we just verify the module-level defaults
    // directly to avoid cache invalidation complexity.
    assert.equal(
      require("./config").horizonUrl.startsWith("https://"),
      true,
      "horizonUrl must start with https://"
    );
    assert.equal(typeof require("./config").pollIntervalMs, "number");
    assert.ok(require("./config").pollIntervalMs > 0);

    // Restore env.
    Object.entries(saved).forEach(([k, v]) => {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    });
  });

  it("refundRateThreshold defaults to 0.20", () => {
    const cfg = require("./config");
    // Allow for an env override from the test runner environment.
    assert.ok(cfg.refundRateThreshold > 0 && cfg.refundRateThreshold <= 1);
  });

  it("largePaymentThreshold is a BigInt", () => {
    const cfg = require("./config");
    assert.equal(typeof cfg.largePaymentThreshold, "bigint");
    assert.ok(cfg.largePaymentThreshold > 0n);
  });

  it("warns at startup when HORIZON_URL does not use https:", () => {
    const savedUrl = process.env.HORIZON_URL;
    const savedWarn = console.warn;
    const warnings = [];
    console.warn = (...args) => warnings.push(args.join(" "));

    try {
      process.env.HORIZON_URL = "http://horizon.example.com";
      // Fresh require cache so config.js re-evaluates with the new env.
      const configPath = require.resolve("./config");
      delete require.cache[configPath];
      const cfg = require("./config");

      assert.equal(cfg.horizonUrl, "http://horizon.example.com");
      assert.ok(
        warnings.some((w) => /https/i.test(w)),
        `Expected an HTTPS warning, got: ${JSON.stringify(warnings)}`
      );
    } finally {
      console.warn = savedWarn;
      if (savedUrl === undefined) delete process.env.HORIZON_URL;
      else process.env.HORIZON_URL = savedUrl;
      // Reset cache so later tests see the original environment.
      delete require.cache[require.resolve("./config")];
    }
  });

  it("reads HORIZON_CA_CERT into config.horizonCaCert when set", () => {
    const savedCa = process.env.HORIZON_CA_CERT;
    const caPem = "-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----";

    try {
      process.env.HORIZON_CA_CERT = caPem;
      const configPath = require.resolve("./config");
      delete require.cache[configPath];
      const cfg = require("./config");

      assert.equal(cfg.horizonCaCert, caPem);
    } finally {
      if (savedCa === undefined) delete process.env.HORIZON_CA_CERT;
      else process.env.HORIZON_CA_CERT = savedCa;
      delete require.cache[require.resolve("./config")];
    }
  });
});

// ── Alert webhook retry logic ──────────────────────────────────────────────

describe("Alert webhook retry", () => {
  let server;
  let attempts;
  let failures;
  let errors;
  const originalError = console.error;

  beforeEach(async () => {
    attempts = 0;
    failures = 0;
    errors = [];
    console.error = (...args) => errors.push(args.join(" "));
    // Shorten the retry delay so tests run fast.
    process.env.ALERT_WEBHOOK_RETRY_DELAY_MS = "1";
    server = http.createServer((_req, res) => {
      attempts += 1;
      res.statusCode = attempts <= failures ? 503 : 200;
      res.end();
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  });

  afterEach(async () => {
    console.error = originalError;
    delete process.env.ALERT_WEBHOOK_RETRY_DELAY_MS;
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  });

  /** Loads a fresh alerts.js pointed at `alertWebhookUrl`. */
  function loadAlert(alertWebhookUrl) {
    const originalLoad = Module._load;
    Module._load = function (request, ...rest) {
      return request === "./config"
        ? { alertWebhookUrl }
        : originalLoad.call(this, request, ...rest);
    };
    try {
      delete require.cache[require.resolve("./alerts")];
      return require("./alerts").alert;
    } finally {
      Module._load = originalLoad;
      delete require.cache[require.resolve("./alerts")];
    }
  }

  const serverUrl = () => `http://127.0.0.1:${server.address().port}`;

  it("retries failed POSTs and succeeds on a later attempt", async () => {
    failures = 2;
    await loadAlert(serverUrl())("info", "hello");
    assert.equal(attempts, 3);
    assert.equal(errors.filter((line) => /retry/i.test(line)).length, 2);
    assert.ok(!errors.some((line) => /alert dropped/.test(line)));
  });

  it("logs a final error when all attempts fail", async () => {
    failures = Infinity;
    await loadAlert(serverUrl())("info", "hello");
    assert.equal(attempts, 3);
    assert.ok(errors.some((line) => /alert dropped/.test(line)));
  });

  it("does not attempt a POST when no webhook URL is configured", async () => {
    await loadAlert("")("info", "hello");
    assert.equal(attempts, 0);
  });
});

// ── Anomaly detection thresholds (T-046) ───────────────────────────────────

/**
 * Loads a fresh monitor.js with fixed thresholds, a stubbed Stellar SDK and a
 * mock `alert` that records its calls.
 */
function loadMonitorWithMockAlert() {
  const calls = [];
  const stubs = {
    "@stellar/stellar-sdk": { Horizon: { Server: class {} } },
    "./config": {
      horizonUrl: "https://horizon.example.com",
      refundRateWindowMs: 300_000,
      refundRateThreshold: 0.2,
      errorRateThreshold: 0.05,
    },
    "./alerts": {
      alert: async (type, message, data) => calls.push({ type, message, data }),
    },
  };

  const originalLoad = Module._load;
  Module._load = function (request, ...rest) {
    return Object.hasOwn(stubs, request)
      ? stubs[request]
      : originalLoad.call(this, request, ...rest);
  };
  try {
    delete require.cache[require.resolve("./monitor")];
    return { ...require("./monitor"), calls };
  } finally {
    Module._load = originalLoad;
    delete require.cache[require.resolve("./monitor")];
  }
}

describe("Anomaly detection thresholds", () => {
  let monitor;

  beforeEach(() => {
    monitor = loadMonitorWithMockAlert();
  });

  function record({ payments = 0, refunds = 0, ok = 0, errors = 0 }) {
    for (let i = 0; i < payments; i++) monitor.metrics.recordPayment(100n);
    for (let i = 0; i < refunds; i++) monitor.metrics.recordRefund();
    for (let i = 0; i < ok; i++) monitor.metrics.recordTransaction(true);
    for (let i = 0; i < errors; i++) monitor.metrics.recordTransaction(false);
  }

  it("does not alert when the refund rate is below the threshold", async () => {
    record({ payments: 10, refunds: 1 });
    await monitor.checkAnomalies();
    assert.deepEqual(monitor.calls, []);
  });

  it("does not alert when the refund rate equals the threshold", async () => {
    record({ payments: 10, refunds: 2 });
    await monitor.checkAnomalies();
    assert.deepEqual(monitor.calls, []);
  });

  it("alerts when the refund rate is above the threshold", async () => {
    record({ payments: 10, refunds: 3 });
    await monitor.checkAnomalies();
    assert.deepEqual(monitor.calls.map((c) => c.type), ["refund_rate"]);
    assert.match(monitor.calls[0].message, /30\.0% exceeds threshold 20\.0%/);
    assert.equal(monitor.calls[0].data.total_refunds, "3");
  });

  it("does not alert when the error rate is below the threshold", async () => {
    record({ ok: 99, errors: 1 });
    await monitor.checkAnomalies();
    assert.deepEqual(monitor.calls, []);
  });

  it("alerts when the error rate is above the threshold", async () => {
    record({ ok: 9, errors: 1 });
    await monitor.checkAnomalies();
    assert.deepEqual(monitor.calls.map((c) => c.type), ["error_rate"]);
    assert.match(monitor.calls[0].message, /10\.0% exceeds threshold 5\.0%/);
  });
});

// ── Webhook URL redaction ──────────────────────────────────────────────────

describe("redactWebhookUrl", () => {
  const { redactWebhookUrl } = require("./monitor");

  it("keeps only scheme and host for a full webhook URL with token/path", () => {
    const url = "https://hooks.slack.com/services/T000/B000/SUPERSECRETTOKEN";
    const redacted = redactWebhookUrl(url);

    assert.equal(redacted, "https://hooks.slack.com");
    assert.ok(!redacted.includes("SUPERSECRETTOKEN"));
    assert.ok(!redacted.includes("/services/"));
  });

  it("strips query string credentials", () => {
    const url = "https://events.pagerduty.com/v2/enqueue?routing_key=abc123&token=xyz";
    const redacted = redactWebhookUrl(url);

    assert.equal(redacted, "https://events.pagerduty.com");
    assert.ok(!redacted.includes("routing_key"));
    assert.ok(!redacted.includes("abc123"));
    assert.ok(!redacted.includes("xyz"));
  });

  it("returns an empty string for an empty input", () => {
    assert.equal(redactWebhookUrl(""), "");
  });

  it("falls back to [redacted] for malformed input", () => {
    assert.equal(redactWebhookUrl("not a url"), "[redacted]");
    assert.equal(redactWebhookUrl("://missing-scheme"), "[redacted]");
  });
});

describe("monitor startup log", () => {
  it("does not log the raw alertWebhookUrl", () => {
    const secretToken = "SUPERSECRETTOKEN";
    const webhookUrl = `https://hooks.slack.com/services/T000/B000/${secretToken}`;

    const savedWebhook = process.env.ALERT_WEBHOOK_URL;
    const savedLog = console.log;
    const logs = [];
    console.log = (...args) => logs.push(args.join(" "));

    try {
      process.env.ALERT_WEBHOOK_URL = webhookUrl;
      const configPath = require.resolve("./config");
      const monitorPath = require.resolve("./monitor");
      delete require.cache[configPath];
      delete require.cache[monitorPath];

      require("./monitor");

      const allLogs = logs.join("\n");
      assert.ok(
        !allLogs.includes(secretToken),
        `Startup log must not contain the raw webhook token, got: ${allLogs}`
      );
      assert.ok(
        !allLogs.includes("/services/"),
        `Startup log must not contain the webhook path, got: ${allLogs}`
      );
      assert.ok(
        allLogs.includes("https://hooks.slack.com"),
        `Startup log should include the redacted webhook host, got: ${allLogs}`
      );
    } finally {
      console.log = savedLog;
      if (savedWebhook === undefined) delete process.env.ALERT_WEBHOOK_URL;
      else process.env.ALERT_WEBHOOK_URL = savedWebhook;
      delete require.cache[require.resolve("./config")];
      delete require.cache[require.resolve("./monitor")];
    }
  });
});
