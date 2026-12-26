// SPDX-License-Identifier: MIT
import express from "express";
import morgan from "morgan";
import { randomUUID } from "crypto";
import { createAnalyticsRouter } from "./api";
import {
  requestIdMiddleware,
  errorHandler,
  notFoundHandler,
} from "@shared/error-middleware";

const PORT = Number(process.env.PORT ?? 3100);
const DATABASE_URL = process.env.DATABASE_URL ?? "";
const SHUTDOWN_TIMEOUT_MS = 10_000;

if (!DATABASE_URL) {
  console.error("DATABASE_URL environment variable is required");
  process.exit(1);
}

let shuttingDown = false;
let inFlightOperations = 0;
let resolveDrained: (() => void) | null = null;

function trackOperation<T>(operation: Promise<T>): Promise<T> {
  inFlightOperations += 1;
  return operation.finally(() => {
    inFlightOperations -= 1;
    if (shuttingDown && inFlightOperations === 0 && resolveDrained) {
      resolveDrained();
    }
  });
}

function waitForDrain(timeoutMs: number): Promise<void> {
  if (inFlightOperations === 0) {
    return Promise.resolve();
  }
  return new Promise<void>((resolve) => {
    const timer = setTimeout(() => {
      resolveDrained = null;
      resolve();
    }, timeoutMs);
    resolveDrained = () => {
      clearTimeout(timer);
      resolveDrained = null;
      resolve();
    };
  });
}

const app = express();

const isProduction = process.env.NODE_ENV === "production";
const logFormat = isProduction ? "combined" : "dev";

// Redact credentials from logged URLs (e.g. ?token=..., ?access_token=...)
function redactUrl(url: string): string {
  return url.replace(
    /([?&](?:token|access_token|refresh_token|id_token|api_key|apikey|secret|password)=)[^&#]*/gi,
    "$1[REDACTED]"
  );
}

morgan.token("redacted-url", (req) => redactUrl(req.originalUrl || req.url));
morgan.token("redacted-auth", (req) => {
  const auth = req.headers.authorization;
  return auth ? "[REDACTED]" : "-";
});

const morganFormat = isProduction
  ? ':remote-addr - :remote-user [:date[clf]] ":method :redacted-url HTTP/:http-version" :status :res[content-length] ":referrer" ":user-agent" auth=":redacted-auth"'
  : ":method :redacted-url :status :response-time ms - :res[content-length] auth=:redacted-auth";

app.use(morgan(morganFormat, { stream: process.stdout }));

app.use(requestIdMiddleware);
app.use(express.json());

app.get("/health", (_req, res) => {
  if (shuttingDown) {
    res.status(503).json({ status: "shutting_down" });
    return;
  }
  res.status(200).json({ status: "ok" });
});

app.use(createAnalyticsRouter(DATABASE_URL));

// 404 handler for unmatched routes
app.use(notFoundHandler);

// Shared error middleware must be registered last
app.use(errorHandler);

app.listen(PORT, () => {
  console.log(`[analytics] Service listening on port ${PORT}`);
});
