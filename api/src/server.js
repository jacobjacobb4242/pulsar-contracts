// SPDX-License-Identifier: MIT
import express from "express";
import morgan from "morgan";
import { randomUUID } from "crypto";
import { installLogger } from "./logger.js";
import { errorMiddleware } from "./middleware/errors.js";
import { auditMiddleware } from "./middleware/audit.js";
import merchantsRouter from "./routes/merchants.js";
import paymentsRouter from "./routes/payments.js";
import healthRouter from "./routes/health.js";

export { buildCorsOptions, createApp } from "./app.js";

  if (!isProduction) {
    // Development: allow all origins.
    return {
      origin: true,
      credentials: true,
    };
  }

  // Production: restrict to explicitly allowed origins.
  const allowed = (env.CORS_ORIGINS || env.CORS_ALLOWED_ORIGINS || "")
    .split(",")
    .map((origin) => origin.trim())
    .filter(Boolean);

  return {
    origin: allowed.length > 0 ? allowed : false,
    credentials: true,
  };
}

function normalizeIp(ip) {
  if (!ip) return "";
  // Strip IPv4-mapped IPv6 prefix (e.g. "::ffff:127.0.0.1" -> "127.0.0.1").
  if (ip.startsWith("::ffff:")) return ip.slice(7);
  return ip;
}

function ipv4ToInt(ip) {
  const parts = ip.split(".");
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    const num = Number(part);
    if (!Number.isInteger(num) || num < 0 || num > 255) return null;
    value = (value << 8) | num;
  }
  return value >>> 0;
}

function matchesEntry(clientIp, entry) {
  const ip = normalizeIp(clientIp);
  const rule = entry.trim();
  if (!rule) return false;

  if (rule.includes("/")) {
    const [network, bitsRaw] = rule.split("/");
    const bits = Number(bitsRaw);
    const clientInt = ipv4ToInt(ip);
    const networkInt = ipv4ToInt(network);
    if (clientInt === null || networkInt === null) return false;
    if (!Number.isInteger(bits) || bits < 0 || bits > 32) return false;
    if (bits === 0) return true;
    const mask = (0xffffffff << (32 - bits)) >>> 0;
    return (clientInt & mask) === (networkInt & mask);
  }

  return ip === normalizeIp(rule);
}

export function parseAllowedIps(env = process.env) {
  return (env.ADMIN_ALLOWED_IPS || "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

export function isIpAllowed(clientIp, allowedIps) {
  if (!allowedIps || allowedIps.length === 0) return false;
  return allowedIps.some((entry) => matchesEntry(clientIp, entry));
}

export function buildAdminIpAllowlist(env = process.env) {
  const nodeEnv = env.NODE_ENV || "development";
  const isProduction = nodeEnv === "production";
  const allowedIps = parseAllowedIps(env);

  return function adminIpAllowlist(req, res, next) {
    // Development (or non-production) with no configuration: allow all.
    if (!isProduction && allowedIps.length === 0) {
      return next();
    }

    // Production with no configuration: deny all.
    if (allowedIps.length === 0) {
      const err = new Error("Forbidden");
      err.status = 403;
      err.code = "FORBIDDEN";
      return next(err);
    }

    const clientIp =
      req.ip ||
      (req.socket && req.socket.remoteAddress) ||
      (req.connection && req.connection.remoteAddress) ||
      "";

    if (isIpAllowed(clientIp, allowedIps)) {
      return next();
    }

    const err = new Error("Forbidden");
    err.status = 403;
    err.code = "FORBIDDEN";
    return next(err);
  };
}

// Redact sensitive values from a URL string (e.g. token query parameters).
function redactUrl(url) {
  if (!url) return url;
  try {
    const parsed = new URL(url, "http://localhost");
    let changed = false;
    for (const key of Array.from(parsed.searchParams.keys())) {
      if (/token|secret|key|password|auth/i.test(key)) {
        parsed.searchParams.set(key, "[REDACTED]");
        changed = true;
      }
    }
    if (!changed) return url;
    return parsed.pathname + parsed.search;
  } catch {
    return url;
  }
}

// Custom morgan token that redacts sensitive query parameters from the URL.
morgan.token("redacted-url", (req) => redactUrl(req.originalUrl || req.url));

// Custom morgan token that masks the Authorization header value.
morgan.token("redacted-auth", (req) => {
  const auth = req.headers && req.headers.authorization;
  if (!auth) return "-";
  return "[REDACTED]";
});

// Build a morgan format string that never logs raw auth headers or tokens.
function buildLogFormat(env = process.env) {
  const nodeEnv = env.NODE_ENV || "development";
  const base = nodeEnv === "production" ? "combined" : "dev";
  // Replace the default URL token with the redacted variant and append a
  // masked authorization field so raw credentials are never emitted.
  return base.replace(":url", ":redacted-url") + " auth=:redacted-auth";
}

export function createAccessLogger(env = process.env) {
  return morgan(buildLogFormat(env), {
    stream: process.stdout,
  });
}

// Supported API versions and their lifecycle metadata.
// When v2 is introduced, add it here and set a deprecationDate for v1
// (6 months out) so both versions are served during the overlap period.
export const API_VERSIONS = [
  {
    version: "v1",
    status: "current",
    deprecationDate: null,
  },
];

// Build the versioned routers. Handlers stay version-agnostic so the same
// routers can be mounted under multiple versions during an overlap period.
function buildVersionRouters() {
  return {
    v1: {
      merchants: merchantsRouter,
      payments: paymentsRouter,
    },
  };
}

export function createApp(env = process.env) {
  const app = express();

  // Access logging must be registered early so all requests are captured.
  app.use(createAccessLogger());

  // Attach a request ID to every request for inclusion in error responses.
  app.use((req, res, next) => {
    req.id = req.headers["x-request-id"] || randomUUID();
    res.setHeader("x-request-id", req.id);
    next();
  });

  app.use(express.json());
  app.use(auditMiddleware);

  // Health endpoint (no auth required)
  app.use("/health", healthRouter);

  // Admin endpoints are restricted by IP allowlist (SEC-027).
  const adminIpAllowlist = buildAdminIpAllowlist(env);
  app.use("/admin", adminIpAllowlist);

  // Meta endpoint listing supported versions with deprecation dates.
  app.get("/api", (req, res) => {
    res.json({ versions: API_VERSIONS });
  });

  // Mount versioned routers under /api/<version>/.
  const versionRouters = buildVersionRouters();
  for (const { version } of API_VERSIONS) {
    const routers = versionRouters[version];
    if (!routers) continue;
    const base = `/api/${version}`;
    app.use(`${base}/merchants`, routers.merchants);
    app.use(`${base}/payments`, routers.payments);
  }

  // 404 handler for unmatched routes, using the standard error format.
  app.use((req, res, next) => {
    const err = new Error("Not Found");
    err.status = 404;
    err.code = "NOT_FOUND";
    next(err);
  });

  // Shared error middleware must be registered last, after all routes.
  app.use(errorMiddleware);

  return app;
}

const app = createApp();

const PORT = process.env.PORT || 3000;
if (process.env.NODE_ENV !== "test") {
  app.listen(PORT, () => console.log(`Pulsar API running on port ${PORT}`));
}

export default app;
