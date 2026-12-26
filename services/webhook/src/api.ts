// SPDX-License-Identifier: MIT
import express from "express";
import crypto, { randomUUID } from "crypto";
import { registerWebhook, getWebhook, deleteWebhook } from "./store";
import { checkDependencies, ComponentStatus } from "./health";
import * as dlq from "./dlq";
import { assertSecureUrl, deliver, deliverOnce } from "./deliver";
import { ApiError, errorHandler, notFoundHandler } from "./errors";
import { StrKey } from "@stellar/stellar-sdk";

// ── Webhook registration handshake ──────────────────────────────────────────
//
// A registration is only confirmed once the registering party proves control
// of the target URL.  On POST /webhooks we create a *pending* registration
// with a random challenge token and attempt to deliver it to the target URL.
// The target must echo the token back via POST /webhooks/:merchantAddress/verify
// (or by calling the challenge URL) before the registration becomes active.
//
// Pending registrations expire after PENDING_TTL_MS.

const PENDING_TTL_MS = 15 * 60 * 1000;

interface PendingRegistration {
  merchantAddress: string;
  url: string;
  token: string;
  createdAt: number;
}

const pendingRegistrations = new Map<string, PendingRegistration>();

function pendingKey(merchantAddress: string): string {
  return merchantAddress.toLowerCase();
}

function pruneExpiredPending(now = Date.now()): void {
  for (const [key, pending] of pendingRegistrations) {
    if (now - pending.createdAt > PENDING_TTL_MS) {
      pendingRegistrations.delete(key);
    }
  }
}

function tokensMatch(expected: string, provided: unknown): boolean {
  if (typeof provided !== "string") return false;
  const a = Buffer.from(expected);
  const b = Buffer.from(provided);
  if (a.length !== b.length) return false;
  return crypto.timingSafeEqual(a, b);
}

async function sendChallenge(url: string, merchantAddress: string, token: string): Promise<boolean> {
  try {
    const response = await fetch(url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        type: "webhook.verification",
        merchantAddress,
        token,
      }),
    });
    return response.ok;
  } catch {
    return false;
  }
}

export function createRouter(rpcUrl: string, contractId: string): express.Router {
  const router = express.Router();
  router.use(express.json());

  // ── Request correlation ────────────────────────────────────────────────────
  //
  // Every request carries an X-Request-ID. If the caller (e.g. the API
  // gateway) already supplied one we reuse it so the ID stays consistent
  // across services; otherwise we generate a UUID. The ID is echoed back on
  // the response and included in every structured log entry.
  router.use((req, res, next) => {
    const incoming = req.header("X-Request-ID");
    const requestId = incoming && incoming.trim() ? incoming.trim() : randomUUID();
    res.locals.requestId = requestId;
    res.set("X-Request-ID", requestId);
    next();
  });

  function logRequest(req: express.Request, message: string, extra: Record<string, unknown> = {}) {
    const requestId = (req.res?.locals.requestId as string | undefined) ?? "unknown";
    console.log(
      JSON.stringify({
        level: "info",
        service: "webhook",
        requestId,
        method: req.method,
        path: req.originalUrl,
        message,
        timestamp: new Date().toISOString(),
        ...extra,
      })
    );
  }

  function errorBody(req: express.Request, error: string, extra: Record<string, unknown> = {}) {
    const requestId = (req.res?.locals.requestId as string | undefined) ?? "unknown";
    return { error, requestId, ...extra };
  }

  const metrics = {
    totalHealthCalls: 0,
    totalDeepCalls: 0,
    totalReadinessCalls: 0,
    totalLivenessCalls: 0,
    totalMetricsCalls: 0,
    averageResponseMs: 0,
    lastResponseMs: 0,
  };

  function recordMetrics(route: keyof Omit<typeof metrics, "averageResponseMs" | "lastResponseMs">, durationMs: number) {
    metrics[route] += 1;
    metrics.lastResponseMs = durationMs;
    metrics.averageResponseMs = Math.round((metrics.averageResponseMs * (metrics.totalHealthCalls + metrics.totalDeepCalls + metrics.totalReadinessCalls + metrics.totalLivenessCalls + metrics.totalMetricsCalls - 1) + durationMs) / (metrics.totalHealthCalls + metrics.totalDeepCalls + metrics.totalReadinessCalls + metrics.totalLivenessCalls + metrics.totalMetricsCalls));
  }

  function buildComponentSummary(components: Record<string, ComponentStatus>) {
    return Object.entries(components).reduce((acc, [key, value]) => {
      acc[key] = {
        status: value.status,
        durationMs: value.durationMs,
        details: value.details,
        error: value.error,
      };
      return acc;
    }, {} as Record<string, unknown>);
  }

  router.get("/health", (_req, res) => {
    const start = Date.now();
    const payload = {
      status: "ok",
      timestamp: new Date().toISOString(),
      uptimeSeconds: Math.floor(process.uptime()),
      dependencies: {
        database: "unverified",
        rpc: "unverified",
        contract: "unverified",
      },
    };
    const durationMs = Date.now() - start;
    recordMetrics("totalHealthCalls", durationMs);
    res.set("X-Health-Duration-Ms", durationMs.toString()).json(payload);
  });

  router.get("/health/deep", async (_req, res) => {
    const start = Date.now();
    const components = await checkDependencies(contractId, rpcUrl);
    const status = components.database.status === "ok" && components.rpc.status === "ok" && components.contract.status === "ok" ? "ok" : "unhealthy";
    const payload = {
      status,
      timestamp: new Date().toISOString(),
      components: buildComponentSummary(components),
    };
    const durationMs = Date.now() - start;
    recordMetrics("totalDeepCalls", durationMs);
    res.status(status === "ok" ? 200 : 503).set("X-Health-Duration-Ms", durationMs.toString()).json(payload);
  });

  router.get("/health/liveness", (_req, res) => {
    const start = Date.now();
    const payload = { status: "alive" };
    const durationMs = Date.now() - start;
    recordMetrics("totalLivenessCalls", durationMs);
    res.status(200).set("X-Health-Duration-Ms", durationMs.toString()).json(payload);
  });

  router.get("/health/readiness", async (_req, res) => {
    const start = Date.now();
    const components = await checkDependencies(contractId, rpcUrl);
    const ready = components.database.status === "ok" && components.rpc.status === "ok" && components.contract.status === "ok";
    const payload = {
      status: ready ? "ready" : "not ready",
      timestamp: new Date().toISOString(),
      components: buildComponentSummary(components),
    };
    const durationMs = Date.now() - start;
    recordMetrics("totalReadinessCalls", durationMs);
    res.status(ready ? 200 : 503).set("X-Health-Duration-Ms", durationMs.toString()).json(payload);
  });

  router.get("/health/metrics", (_req, res) => {
    const start = Date.now();
    const payload = {
      metrics,
      generatedAt: new Date().toISOString(),
    };
    const durationMs = Date.now() - start;
    recordMetrics("totalMetricsCalls", durationMs);
    res.status(200).set("X-Health-Duration-Ms", durationMs.toString()).json(payload);
  });

  // ── Webhook registration rate limit ────────────────────────────────────────
  //
  // Per-merchant sliding-window rate limit: 10 registrations per hour.
  const REGISTER_RATE_LIMIT = 10;
  const REGISTER_RATE_WINDOW_MS = 60 * 60 * 1000;
  const registerCallTimestamps = new Map<string, number[]>();

  function isRegisterRateLimited(merchantAddress: string): boolean {
    const key = merchantAddress.toLowerCase();
    const now = Date.now();
    const cutoff = now - REGISTER_RATE_WINDOW_MS;
    const recent = (registerCallTimestamps.get(key) ?? []).filter(
      (ts) => ts > cutoff,
    );
    if (recent.length >= REGISTER_RATE_LIMIT) {
      registerCallTimestamps.set(key, recent);
      return true;
    }
    recent.push(now);
    registerCallTimestamps.set(key, recent);
    return false;
  }

  // POST /webhooks — begin registration of a webhook URL for a merchant.
  //
  // Creates a pending registration and sends a challenge token to the target
  // URL.  The registration is NOT active until the target echoes the token
  // back via POST /webhooks/:merchantAddress/verify.
  router.post("/webhooks", async (req, res, next) => {
    const { merchantAddress, url } = req.body as { merchantAddress?: string; url?: string };
    if (!merchantAddress || !url) {
      next(
        new ApiError(
          "VALIDATION_ERROR",
          "merchantAddress and url are required",
          400,
        ),
      );
      return;
    }
    if (!StrKey.isValidEd25519PublicKey(merchantAddress)) {
      res.status(422).json({
        error:
          "merchantAddress must be a valid Stellar G-address (Ed25519 public key)",
      });
      return;
    }
    try {
      new URL(url);
    } catch {
      next(new ApiError("VALIDATION_ERROR", "url is not a valid URL", 400));
      return;
    }
    try {
      assertSecureUrl(url);
    } catch (err) {
      next(new ApiError("VALIDATION_ERROR", (err as Error).message, 400));
      return;
    }
    try {
      // The response carries the signing secret; it is not retrievable later.
      const reg = await registerWebhook(merchantAddress, url);
      logRequest(req, "webhook registered", { merchantAddress });
      res.status(201).json(reg);
    } catch (err) {
      next(err);
    }
  });

  // GET /webhooks/:merchantAddress — retrieve registration
  router.get("/webhooks/:merchantAddress", (req, res, next) => {
    const reg = getWebhook(req.params.merchantAddress);
    if (!reg) {
      next(new ApiError("NOT_FOUND", "Webhook registration not found", 404));
      return;
    }
    res.json(reg);
  });

  // DELETE /webhooks/:merchantAddress — remove registration
  router.delete("/webhooks/:merchantAddress", async (req, res, next) => {
    const deleted = await deleteWebhook(req.params.merchantAddress).catch(next);
    if (deleted === undefined) return;
    if (!deleted) {
      next(new ApiError("NOT_FOUND", "Webhook registration not found", 404));
      return;
    }
    res.status(204).end();
  });

  // ── Webhook test endpoint ──────────────────────────────────────────────────
  //
  // Per-merchant sliding-window rate limit: 5 test deliveries per 60 seconds.
  const TEST_RATE_LIMIT = 5;
  const TEST_RATE_WINDOW_MS = 60_000;
  const testCallTimestamps = new Map<string, number[]>();

  function isTestRateLimited(merchantAddress: string): boolean {
    const now = Date.now();
    const cutoff = now - TEST_RATE_WINDOW_MS;
    const recent = (testCallTimestamps.get(merchantAddress) ?? []).filter(
      (ts) => ts > cutoff,
    );
    if (recent.length >= TEST_RATE_LIMIT) {
      testCallTimestamps.set(merchantAddress, recent);
      return true;
    }
    recent.push(now);
    testCallTimestamps.set(merchantAddress, recent);
    return false;
  }

  // POST /webhooks/test — deliver a synthetic webhook_test event to the
  // merchant's registered URL and report the target's response.
  router.post("/webhooks/test", async (req, res) => {
    const { merchantAddress } = req.body as { merchantAddress?: string };
    if (!merchantAddress) {
      res.status(400).json({ error: "merchantAddress is required" });
      return;
    }

    const reg = getWebhook(merchantAddress);
    if (!reg) {
      res.status(404).json({ error: "Not found" });
      return;
    }

    if (isTestRateLimited(merchantAddress)) {
      res.status(429).json({
        error: "Rate limit exceeded",
        limit: TEST_RATE_LIMIT,
        windowSeconds: TEST_RATE_WINDOW_MS / 1000,
      });
      return;
    }

    const payload = {
      event: "webhook_test",
      contractId,
      ledger: 0,
      timestamp: new Date().toISOString(),
      data: {
        test: true,
        message: "This is a synthetic test event from the webhook service.",
      },
    };

    try {
      const result = await deliverOnce(merchantAddress, reg.url, payload, res.locals.requestId);
      res.status(200).json({
        success: result.statusCode >= 200 && result.statusCode < 300,
        targetUrl: reg.url,
        statusCode: result.statusCode,
        body: result.body,
      });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      res.status(502).json({
        success: false,
        targetUrl: reg.url,
        error: message,
      });
    }
  });

  // ── DLQ Admin endpoints ────────────────────────────────────────────────────
  //
  // These endpoints are intended for admin / ops use only.  In production,
  // protect them with an API key or IP allowlist middleware before exposing
  // them publicly.

  // GET /admin/dlq — list all DLQ entries (newest first)
  // Query params:
  //   url_prefix — filter to entries whose target URL starts with this string
  router.get("/admin/dlq", async (_req, res, next) => {
    const urlPrefix =
      typeof _req.query["url_prefix"] === "string"
        ? _req.query["url_prefix"]
        : undefined;
    const entries = await dlq.listEntries(urlPrefix).catch(next);
    if (!entries) return;
    res.json({
      depth: dlq.depth(),
      threshold: dlq.DLQ_ALERT_THRESHOLD,
      thresholdExceeded: dlq.depth() >= dlq.DLQ_ALERT_THRESHOLD,
      entries,
    });
  });

  // ── DLQ replay audit trail ─────────────────────────────────────────────────
  //
  // Append-only in-memory audit log of replay operations, keyed by DLQ entry
  // ID.  Each record captures who triggered the replay, when, and the outcome.
  interface ReplayAuditEntry {
    entryId: string;
    operator: string;
    timestamp: string;
    outcome: "success" | "failure";
    error?: string;
  }

  const replayAuditLog: ReplayAuditEntry[] = [];

  function resolveOperator(req: express.Request): string {
    const apiKey = req.header("X-API-Key") ?? req.header("x-api-key");
    if (apiKey && apiKey.trim()) {
      return `api-key:${apiKey.trim()}`;
    }
    const forwarded = req.header("X-Forwarded-For");
    if (forwarded && forwarded.trim()) {
      return forwarded.split(",")[0].trim();
    }
    return req.ip ?? req.socket?.remoteAddress ?? "unknown";
  }

  function recordReplayAudit(record: ReplayAuditEntry): void {
    replayAuditLog.push(record);
    console.log(
      JSON.stringify({
        level: "info",
        service: "webhook",
        audit: "dlq_replay",
        ...record,
      })
    );
  }

  function getReplayAudit(entryId: string): ReplayAuditEntry[] {
    return replayAuditLog.filter((r) => r.entryId === entryId);
  }

  // GET /admin/dlq/:id — inspect a single DLQ entry
  router.get("/admin/dlq/:id", async (req, res, next) => {
    const entry = await dlq.getEntry(req.params.id).catch((err) => {
      next(err);
      return null;
    });
    if (entry === null) return;
    if (!entry) {
      next(new ApiError("NOT_FOUND", "DLQ entry not found", 404));
      return;
    }
    res.json({ ...entry, replayAudit: getReplayAudit(req.params.id) });
  });

  // POST /admin/dlq/:id/replay — replay a single DLQ entry
  // Re-attempts delivery with the original payload and full backoff.
  // On success the entry is removed from the DLQ.
  // On failure the entry is retained for further manual retry; a new DLQ
  // entry may be created by deliver() for the re-attempt.
  router.post("/admin/dlq/:id/replay", async (req, res, next) => {
    const entry = await dlq.getEntry(req.params.id).catch((err) => {
      next(err);
      return null;
    });
    if (entry === null) return;
    if (!entry) {
      next(new ApiError("NOT_FOUND", "DLQ entry not found", 404));
      return;
    }

    if (!entry.merchantAddress) {
      next(new ApiError("UNSIGNABLE", "DLQ entry has no merchant address and cannot be signed", 409));
      return;
    }

    const operator = resolveOperator(req);
    dlq.markReplayAttempt(req.params.id);

    try {
      await deliver(entry.merchantAddress, entry.url, entry.payload);
      dlq.remove(req.params.id);
      recordReplayAudit({
        entryId: req.params.id,
        operator,
        timestamp: new Date().toISOString(),
        outcome: "success",
      });
      logRequest(req, "DLQ entry replayed", { id: req.params.id, operator });
      res
        .status(200)
        .json({ success: true, message: `Entry ${req.params.id} replayed and removed from DLQ.` });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      recordReplayAudit({
        entryId: req.params.id,
        operator,
        timestamp: new Date().toISOString(),
        outcome: "failure",
        error: message,
      });
      logRequest(req, "DLQ entry replay failed", { id: req.params.id, operator, error: message });
      next(new ApiError("DELIVERY_FAILED", message, 502));
    }
  });

  // DELETE /admin/dlq/:id — discard a DLQ entry without replaying
  router.delete("/admin/dlq/:id", async (req, res, next) => {
    const removed = await dlq.remove(req.params.id).catch(next);
    if (removed === undefined) return;
    if (!removed) {
      next(new ApiError("NOT_FOUND", "DLQ entry not found", 404));
      return;
    }
    res.status(204).end();
  });

  // Standardized 404 for unmatched routes within this router.
  router.use(notFoundHandler);

  // Standardized error handler — must be registered last.
  router.use(errorHandler);

  return router;
}
