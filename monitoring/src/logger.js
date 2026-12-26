// SPDX-License-Identifier: MIT
"use strict";

const { format } = require("node:util");
const pino = require("pino");

/**
 * Optional structured JSON logging. When `LOG_FORMAT=json`, every `console.*`
 * call in the process is emitted as one pino JSON line on stdout; otherwise
 * console output is left untouched. See docs/LOGGING.md for the schema.
 */
function installLogger(service, destination) {
  if ((process.env.LOG_FORMAT ?? "").toLowerCase() !== "json") return;

  const logger = pino(
    {
      level: process.env.LOG_LEVEL || "info",
      base: { service },
      timestamp: pino.stdTimeFunctions.isoTime,
      formatters: { level: (label) => ({ level: label }) },
    },
    destination ?? pino.destination({ dest: 1, sync: true })
  );

  const write =
    (level) =>
    (...args) => {
      const fields = {};
      const requestId = /^\[requestId=([^\]]+)\]$/.exec(String(args[0]));
      if (requestId) {
        fields.requestId = requestId[1];
        args = args.slice(1);
      }
      const err = args.find((arg) => arg instanceof Error);
      if (err) fields.err = err;
      const text = args.map((arg) => (arg instanceof Error ? arg.message : arg));
      logger[level](fields, format(...text));
    };

  console.debug = write("debug");
  console.log = write("info");
  console.info = write("info");
  console.warn = write("warn");
  console.error = write("error");
}

module.exports = { installLogger };
