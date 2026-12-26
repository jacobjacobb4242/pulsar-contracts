// SPDX-License-Identifier: MIT
import { Router } from "express";
import rateLimit from "express-rate-limit";
import { nativeToScVal, scValToNative, xdr } from "@stellar/stellar-sdk";
import { invoke, view, validateStellarAddress } from "../contractClient.js";
import { CircuitOpenError } from "../circuitBreaker.js";

// Version-agnostic payments router. Mount under a versioned prefix, e.g.
// app.use("/api/v1/payments", paymentsRouter) and later "/api/v2/payments".
const router = Router();

const PAYMENTS_RPM = parseInt(process.env.RATE_LIMIT_PAYMENTS_RPM, 10) || 20;

const paymentsLimiter = rateLimit({
  windowMs: 60 * 1000,
  limit: PAYMENTS_RPM,
  standardHeaders: true,
  legacyHeaders: false,
  handler: (req, res, next, options) => {
    const resetTime = req.rateLimit?.resetTime;
    const retryAfter = resetTime
      ? Math.max(0, Math.ceil((new Date(resetTime).getTime() - Date.now()) / 1000))
      : Math.ceil(options.windowMs / 1000);
    res.set("Retry-After", String(retryAfter));
    res.status(429).json({
      error: { code: "TooManyRequests", message: "Too many payment requests, please retry later" },
    });
  },
});

/**
 * Resolve the correlation ID for the current request. The request-ID
 * middleware attaches it to `req.id`; fall back to the response header
 * (set by the middleware) so downstream calls always receive a value.
 */
function requestId(req) {
  return req.id || res_getRequestId(req);
}

function res_getRequestId(req) {
  return (req.res && req.res.getHeader && req.res.getHeader("X-Request-ID")) || undefined;
}

/**
 * POST /api/v1/payments (mounted at /api/v1/payments; version-agnostic router)
 * Headers: { Idempotency-Key }
 * Body: { payer, order: { order_id, merchant_address, payer, token, amount, description, expires_at }, signature }
 */
router.post("/", paymentsLimiter, async (req, res, next) => {
  try {
    const idempotencyKey = req.get("Idempotency-Key");

    if (idempotencyKey) {
      const cached = getCachedResponse(idempotencyKey);
      if (cached) {
        return res.status(cached.status).json({ ...cached.body, idempotent: true });
      }
    }

    const { payer, order, signature } = req.body;
    if (!payer || !order || !signature) {
      throw new ApiError(422, "InvalidInput", "Missing required fields");
    }
    const addressFields = [
      ["payer", payer],
      ["order.merchant_address", order.merchant_address],
      ["order.payer", order.payer],
      ["order.token", order.token],
    ];
    for (const [field, value] of addressFields) {
      if (!validateStellarAddress(value)) {
        return res.status(422).json({ error: { code: "InvalidAddress", message: `${field} is not a valid Stellar address` } });
      }
    }
    const requestIdValue = requestId(req);
    req.log?.info?.({ requestId: requestIdValue, action: "process_payment" }, "Processing payment");
    await invoke(
      "process_payment_with_signature",
      [
        nativeToScVal(payer, { type: "address" }),
        orderToScVal(order),
        nativeToScVal(Buffer.from(signature, "hex"), { type: "bytes" }),
      ],
      { requestId: requestIdValue }
    );
    res.status(201).json({ message: "Payment processed" });
  } catch (err) {
    next(err);
  }
});

const MAX_BATCH_SIZE = 50;
const MAX_PAGE_SIZE = parseInt(process.env.MAX_PAGE_SIZE, 10) || 100;

/**
 * POST /api/v1/payments/batch (mounted at /api/v1/payments; version-agnostic router)
 * Body: { payer, orders: [{ order_id, merchant_address, payer, token, amount, description, expires_at, signature }] }
 * Accepts up to 50 orders; each is submitted as a separate Soroban transaction.
 */
router.post("/batch", async (req, res, next) => {
  try {
    const { payer, orders } = req.body;
    if (!payer || !Array.isArray(orders)) {
      return res.status(422).json({ error: { code: "InvalidInput", message: "Missing required fields: payer and orders array" } });
    }
    if (orders.length === 0) {
      return res.status(422).json({ error: { code: "InvalidInput", message: "orders array must not be empty" } });
    }
    if (orders.length > MAX_BATCH_SIZE) {
      return res.status(422).json({
        error: { code: "InvalidInput", message: `Batch size exceeds limit of ${MAX_BATCH_SIZE} orders` },
      });
    }

    const results = [];
    for (let i = 0; i < orders.length; i++) {
      const order = orders[i];
      const orderId = order?.order_id;
      try {
        if (!order || !order.order_id || !order.merchant_address || !order.payer || !order.token || order.amount == null || !order.signature) {
          throw Object.assign(new Error("Missing required order fields"), { code: "InvalidInput" });
        }
        const txHash = await invoke("process_payment_with_signature", [
          nativeToScVal(order.payer, { type: "address" }),
          orderToScVal(order),
          nativeToScVal(Buffer.from(order.signature, "hex"), { type: "bytes" }),
        ]);
        results.push({ index: i, order_id: orderId, success: true, tx_hash: txHash ?? null });
      } catch (err) {
        // Nothing was submitted yet: fail the whole batch with a 503. Later on,
        // report per order so earlier successes are not lost.
        if (err instanceof CircuitOpenError && !results.some((r) => r.success)) throw err;
        results.push({
          index: i,
          order_id: orderId ?? null,
          success: false,
          error: {
            code: err?.code ?? "PaymentFailed",
            message: err?.message ?? "Payment processing failed",
          },
        });
      }
    }

    const succeeded = results.filter((r) => r.success).length;
    res.status(200).json({
      results,
      summary: { total: results.length, succeeded, failed: results.length - succeeded },
    });
  } catch (err) {
    next(err);
  }
});

/**
 * GET /api/v1/payments/:id (mounted at /api/v1/payments; version-agnostic router)
 * Query: { caller }
 */
router.get("/:id", async (req, res, next) => {
  try {
    const { caller } = req.query;
    if (!caller) {
      throw new ApiError(422, "InvalidInput", "caller query param required");
    }
    if (!validateStellarAddress(caller)) {
      return res.status(422).json({ error: { code: "InvalidAddress", message: "caller is not a valid Stellar address" } });
    }
    const requestIdValue = requestId(req);
    req.log?.info?.({ requestId: requestIdValue, action: "get_payment_by_id" }, "Fetching payment");
    const result = await view(
      "get_payment_by_id",
      [
        nativeToScVal(caller, { type: "address" }),
        nativeToScVal(Buffer.from(req.params.id), { type: "bytes" }),
      ],
      { requestId: requestIdValue }
    );
    res.json(scValToNative(result));
  } catch (err) {
    next(err);
  }
});

/**
 * GET /api/v1/payments (mounted at /api/v1/payments; version-agnostic router)
 * Query: { merchant, cursor, limit, date_start, date_end, amount_min, amount_max, status, sort_field, sort_order, format }
 * When format=csv, returns a CSV attachment instead of JSON.
 */
router.get("/", async (req, res, next) => {
  try {
    const { merchant, cursor, limit = 10, date_start, date_end, amount_min, amount_max, status = "Any", sort_field = "Date", sort_order = "Descending", format } = req.query;
    if (!merchant) {
      throw new ApiError(422, "InvalidInput", "merchant query param required");
    }
    if (!validateStellarAddress(merchant)) {
      return res.status(422).json({ error: { code: "InvalidAddress", message: "merchant is not a valid Stellar address" } });
    }

    const parsedLimit = parseInt(limit, 10);
    if (!Number.isInteger(parsedLimit) || parsedLimit < 1 || parsedLimit > MAX_PAGE_SIZE) {
      return res.status(422).json({
        error: {
          code: "InvalidInput",
          message: `limit must be between 1 and ${MAX_PAGE_SIZE}`,
        },
      });
    }

    const filter = buildFilter({ date_start, date_end, amount_min, amount_max, status });

    const requestIdValue = requestId(req);
    req.log?.info?.({ requestId: requestIdValue, action: "get_merchant_payment_history" }, "Fetching merchant payment history");
    const result = await view(
      "get_merchant_payment_history",
      [
        nativeToScVal(merchant, { type: "address" }),
        cursor ? nativeToScVal(Buffer.from(cursor), { type: "bytes" }) : xdr.ScVal.scvVoid(),
        nativeToScVal(parseInt(limit, 10), { type: "u32" }),
        filter,
        xdr.ScVal.scvVec([xdr.ScVal.scvSymbol(sort_field)]),
        xdr.ScVal.scvVec([xdr.ScVal.scvSymbol(sort_order)]),
      ],
      { requestId: requestIdValue }
    );
    res.json(scValToNative(result));
  } catch (err) {
    next(err);
  }
});

const CSV_COLUMNS = ["order_id", "merchant_address", "payer", "token", "amount", "status", "paid_at"];

function csvEscape(value) {
  if (value == null) return "";
  let str;
  if (Buffer.isBuffer(value)) {
    str = value.toString("hex");
  } else if (typeof value === "object") {
    str = JSON.stringify(value);
  } else {
    str = String(value);
  }
  if (/[",\r\n]/.test(str)) {
    return `"${str.replace(/"/g, '""')}"`;
  }
  return str;
}

function toCsv(data) {
  const records = Array.isArray(data) ? data : (data?.records ?? []);
  const lines = [CSV_COLUMNS.join(",")];
  for (const record of records) {
    lines.push(CSV_COLUMNS.map((col) => csvEscape(record?.[col])).join(","));
  }
  return lines.join("\r\n") + "\r\n";
}

function orderToScVal(order) {
  return xdr.ScVal.scvMap([
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("order_id"), val: nativeToScVal(Buffer.from(order.order_id), { type: "bytes" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("merchant_address"), val: nativeToScVal(order.merchant_address, { type: "address" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("payer"), val: nativeToScVal(order.payer, { type: "address" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("token"), val: nativeToScVal(order.token, { type: "address" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("amount"), val: nativeToScVal(BigInt(order.amount), { type: "i128" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("description"), val: nativeToScVal(order.description, { type: "string" }) }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("expires_at"), val: nativeToScVal(BigInt(order.expires_at ?? 0), { type: "u64" }) }),
  ]);
}

function buildFilter({ date_start, date_end, amount_min, amount_max, status }) {
  const none = xdr.ScVal.scvVoid();
  const opt = (val, type) => val != null ? nativeToScVal(BigInt(val), { type }) : none;
  return xdr.ScVal.scvMap([
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("date_start"), val: opt(date_start, "u64") }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("date_end"), val: opt(date_end, "u64") }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("amount_min"), val: opt(amount_min, "i128") }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("amount_max"), val: opt(amount_max, "i128") }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("token"), val: none }),
    new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("status"), val: xdr.ScVal.scvVec([xdr.ScVal.scvSymbol(status)]) }),
  ]);
}

export { toCsv, csvEscape, CSV_COLUMNS };
export default router;
export { router as paymentsRouter };
