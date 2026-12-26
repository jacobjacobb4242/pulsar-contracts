/**
 * redact.js — PII redaction helpers for monitoring log output (SEC-031).
 *
 * Payer addresses and other Stellar strkeys are replaced with a short,
 * stable SHA-256 fingerprint unless LOG_PII=true is explicitly set. The
 * fingerprint lets operators correlate log lines without exposing the
 * underlying address.
 */

"use strict";

const crypto = require("crypto");

/** Stellar account (G...), contract (C...) and muxed (M...) strkeys. */
const STRKEY_RE = /\b[GCM][A-Z2-7]{55}(?:[A-Z2-7]{13})?\b/g;

function piiLoggingEnabled(env = process.env) {
  return String(env.LOG_PII ?? "false").toLowerCase() === "true";
}

function hashAddress(address) {
  const digest = crypto.createHash("sha256").update(address).digest("hex");
  return `addr:${digest.slice(0, 12)}`;
}

/**
 * Recursively redact Stellar addresses from a string / array / object.
 *
 * @param {*} value
 * @param {{ logPii?: boolean }} [opts]
 * @returns {*} A redacted copy (input is not mutated).
 */
function redact(value, opts = {}) {
  const logPii = opts.logPii ?? piiLoggingEnabled();
  if (logPii) return value;
  return redactInner(value);
}

function redactInner(value) {
  if (typeof value === "string") {
    return value.replace(STRKEY_RE, (m) => hashAddress(m));
  }
  if (Array.isArray(value)) return value.map(redactInner);
  if (value && typeof value === "object") {
    const out = {};
    for (const [k, v] of Object.entries(value)) out[k] = redactInner(v);
    return out;
  }
  return value;
}

module.exports = { redact, hashAddress, piiLoggingEnabled };
