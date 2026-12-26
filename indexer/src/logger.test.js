// SPDX-License-Identifier: MIT
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { installLogger } = require("./logger");

test("LOG_FORMAT=json turns console calls into structured lines", () => {
  const original = { ...console };
  const lines = [];
  process.env.LOG_FORMAT = "json";
  try {
    installLogger("svc", { write: (line) => lines.push(JSON.parse(line)) });
    console.log("[requestId=abc]", "hello %s", "world");
    console.error("failed:", new Error("boom"));
  } finally {
    Object.assign(console, original);
    delete process.env.LOG_FORMAT;
  }
  assert.equal(lines[0].level, "info");
  assert.equal(lines[0].service, "svc");
  assert.equal(lines[0].requestId, "abc");
  assert.equal(lines[0].msg, "hello world");
  assert.equal(lines[1].level, "error");
  assert.equal(lines[1].err.message, "boom");
});

test("console is untouched by default", () => {
  const log = console.log;
  installLogger("svc");
  assert.equal(console.log, log);
});
