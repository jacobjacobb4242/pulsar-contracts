// SPDX-License-Identifier: MIT
import { createHash } from "node:crypto";
import rateLimit from "express-rate-limit";
import { intFromEnv } from "../env";

/**
 * Per-API-key rate limiter. Must be mounted after API-key authentication.
 * Over-limit requests get a 429 with a `Retry-After` header.
 */
export function createRateLimiter() {
  return rateLimit({
    windowMs: intFromEnv("ANALYTICS_RATE_LIMIT_WINDOW_SECONDS", 60) * 1000,
    limit: intFromEnv("ANALYTICS_RATE_LIMIT_MAX", 60),
    standardHeaders: true,
    legacyHeaders: false,
    keyGenerator: (req) => {
      // Same normalisation as requireApiKey, so spacing or casing of the
      // header cannot be used to obtain a fresh bucket.
      const key = (req.header("authorization") ?? "")
        .trim()
        .replace(/^Bearer\s+/i, "");
      return createHash("sha256").update(key).digest("hex");
    },
    message: {
      error: { code: "RATE_LIMITED", message: "Too many requests, please try again later" },
    },
  });
}
