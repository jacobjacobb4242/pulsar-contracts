// SPDX-License-Identifier: MIT
/**
 * alerts.js — Alert dispatcher for the Pulsar contract monitor.
 *
 * Supported channels:
 *   - stdout (always)
 *   - Webhook (Slack / PagerDuty / generic HTTP POST) when ALERT_WEBHOOK_URL
 *     is configured.
 */

"use strict";

const config = require("./config");

/**
 * Redact a URL so only its host (domain) is shown, hiding path/query/token.
 *
 * @param {string} url
 * @returns {string}
 */
function redactUrl(url) {
  if (!url || typeof url !== "string") return "[redacted]";
  try {
    const parsed = new URL(url);
    return `${parsed.protocol}//${parsed.host}/[redacted]`;
  } catch {
    return "[redacted]";
  }
}

/**
 * Recursively redact sensitive keys from a payload object before logging.
 *
 * @param {*} value
 * @returns {*}
 */
function redactSensitive(value) {
  if (Array.isArray(value)) return value.map(redactSensitive);
  if (value && typeof value === "object") {
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      if (/secret|token|password|webhook|apikey|api_key|authorization/i.test(k)) {
        out[k] = "[redacted]";
      } else {
        out[k] = redactSensitive(v);
      }
    }
    return out;
  }
  return value;
}

/**
 * Fire an alert.
 *
 * @param {"refund_rate" | "large_payment" | "error_rate" | "info"} type
 * @param {string} message  Human-readable description.
 * @param {object} [data]   Optional structured payload attached to the alert.
 */
async function alert(type, message, data = {}) {
  const payload = {
    source: "pulsar-contract-monitor",
    contract_id: config.contractId,
    alert_type: type,
    message,
    data,
    timestamp: new Date().toISOString(),
  };

  // Always log to stdout (redact any sensitive fields in the data payload).
  const prefix = type === "info" ? "[INFO]" : "[ALERT]";
  console.log(
    `${prefix} [${type}] ${message}`,
    JSON.stringify(redactSensitive(data))
  );

  // Optionally POST to a webhook, with retries.
  if (config.alertWebhookUrl) {
    const MAX_ATTEMPTS = 3;
    const RETRY_DELAY_MS = Number(process.env.ALERT_WEBHOOK_RETRY_DELAY_MS ?? 5000);

    const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

    let lastError = null;

    for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt++) {
      try {
        const { default: fetch } = await import("node-fetch");
        const res = await fetch(config.alertWebhookUrl, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        });
        if (res.ok) {
          lastError = null;
          break;
        }
        lastError = new Error(
          `Webhook POST failed: ${res.status} ${res.statusText}`
        );
      } catch (err) {
        lastError = err;
      }

      if (attempt < MAX_ATTEMPTS) {
        console.error(
          `[alerts] Webhook retry ${attempt}/${MAX_ATTEMPTS} to ${redactUrl(
            config.alertWebhookUrl
          )} after failure: ${lastError.message}`
        );
        await sleep(RETRY_DELAY_MS);
      }
    }

    if (lastError) {
      console.error(
        `[alerts] Webhook alert to ${redactUrl(
          config.alertWebhookUrl
        )} failed after ${MAX_ATTEMPTS} attempts, alert dropped:`,
        lastError.message
      );
    }
  }
}

module.exports = { alert, redactUrl, redactSensitive };
