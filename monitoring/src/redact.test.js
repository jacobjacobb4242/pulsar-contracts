"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const { redact, hashAddress, piiLoggingEnabled } = require("./redact");

const PAYER = "GBRPYHIL2CI3FNQ4BXLFMNDLFJUNPU2HY3ZMFSHONUCEOASW7QC7OX2H";

test("redacts Stellar addresses in strings by default", () => {
  const out = redact(`payer=${PAYER} amount=10`, { logPii: false });
  assert.ok(!out.includes(PAYER));
  assert.ok(out.includes(hashAddress(PAYER)));
  assert.ok(out.includes("amount=10"));
});

test("redacts nested objects and arrays without mutating input", () => {
  const input = { event_id: "1", value: [{ type: "address", value: PAYER }] };
  const out = redact(input, { logPii: false });
  assert.equal(out.value[0].value, hashAddress(PAYER));
  assert.equal(input.value[0].value, PAYER);
});

test("hash is stable and short", () => {
  assert.equal(hashAddress(PAYER), hashAddress(PAYER));
  assert.match(hashAddress(PAYER), /^addr:[0-9a-f]{12}$/);
});

test("LOG_PII=true passes values through", () => {
  assert.equal(redact(PAYER, { logPii: true }), PAYER);
});

test("LOG_PII defaults to false", () => {
  assert.equal(piiLoggingEnabled({}), false);
  assert.equal(piiLoggingEnabled({ LOG_PII: "true" }), true);
});
