// SPDX-License-Identifier: MIT
require('dotenv').config();
require('./logger').installLogger('indexer');
const { SorobanRpc, Networks } = require('@stellar/stellar-sdk');
const { Pool } = require('pg');
const express = require('express');
const crypto = require('crypto');
const { createPollErrorTracker, parseThreshold } = require('./pollErrors');

const REQUEST_ID_HEADER = 'X-Request-ID';

function getRequestId(req) {
  const incoming = req.headers[REQUEST_ID_HEADER.toLowerCase()];
  return (typeof incoming === 'string' && incoming.trim()) || crypto.randomUUID();
}

function logWithRequestId(requestId, ...args) {
  console.log(`[requestId=${requestId}]`, ...args);
}

function logErrorWithRequestId(requestId, ...args) {
  console.error(`[requestId=${requestId}]`, ...args);
}

const {
  HORIZON_URL,
  CONTRACT_ID,
  DATABASE_URL,
  PORT = 3001,
  START_LEDGER,
  EVENTS_RETENTION_DAYS = 90,
} = process.env;

// BE-062: escalate after N back-to-back poll failures.
const pollErrors = createPollErrorTracker(parseThreshold(MAX_CONSECUTIVE_POLL_ERRORS));

const db = new Pool({ connectionString: DATABASE_URL });
const app = express();

// Correlation ID middleware: read or generate X-Request-ID, echo it back,
// and expose it to handlers for structured logging.
app.use((req, res, next) => {
  const requestId = getRequestId(req);
  req.requestId = requestId;
  res.setHeader(REQUEST_ID_HEADER, requestId);
  next();
});

app.use(express.json());

// ── Graceful shutdown state ───────────────────────────────────────────────────

const SHUTDOWN_TIMEOUT_MS = 10_000;
let shuttingDown = false;
let inFlight = 0;
let pollTimer = null;
let server = null;

function trackOperation() {
  inFlight += 1;
  let done = false;
  return () => {
    if (done) return;
    done = true;
    inFlight -= 1;
  };
}

async function gracefulShutdown(signal, exitCode = 0) {
  if (shuttingDown) return;
  shuttingDown = true;
  console.log(`Received ${signal}, starting graceful shutdown (timeout ${SHUTDOWN_TIMEOUT_MS}ms)`);

  // Stop scheduling new polls.
  if (pollTimer) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }

  // Wait for in-flight operations to drain, up to the timeout.
  const deadline = Date.now() + SHUTDOWN_TIMEOUT_MS;
  while (inFlight > 0 && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  if (inFlight > 0) {
    console.warn(`Shutdown timeout reached with ${inFlight} operation(s) still in flight`);
  }

  // Stop accepting new HTTP connections.
  if (server) {
    await new Promise((resolve) => server.close(resolve));
  }

  try {
    await db.end();
  } catch (err) {
    console.error('Error closing database pool:', err.message);
  }

  console.log('Graceful shutdown complete');
  process.exit(exitCode);
}

function gracefulShutdownWithCode(code) {
  return gracefulShutdown('POLL_FAILURE', code);
}

process.on('SIGTERM', () => gracefulShutdown('SIGTERM'));
process.on('SIGINT', () => gracefulShutdown('SIGINT'));

// ── REST API ──────────────────────────────────────────────────────────────────

app.get('/health', async (req, res) => {
  if (shuttingDown) {
    return res.status(503).json({ status: 'shutting_down' });
  }
  try {
    await db.query('SELECT 1');
    const { rows } = await db.query('SELECT MAX(ledger) AS last FROM events');
    const lastIndexedLedger = Number(rows[0]?.last) || 0;
    res.status(200).json({ status: 'ok', lastIndexedLedger, dbConnected: true });
  } catch (err) {
    logErrorWithRequestId(req.requestId, 'Health check failed:', err.message);
    res.status(503).json({ status: 'error', lastIndexedLedger: null, dbConnected: false });
  }
});

app.get('/events', async (req, res) => {
  const { type, limit = 50, offset = 0 } = req.query;
  const params = [Number(limit), Number(offset)];
  let where = '';
  if (type) { where = 'WHERE event_type = $3'; params.push(type); }
  logWithRequestId(req.requestId, `GET /events type=${type ?? 'all'} limit=${limit} offset=${offset}`);
  const { rows } = await db.query(
    `SELECT * FROM events ${where} ORDER BY ledger DESC LIMIT $1 OFFSET $2`,
    params
  );
  res.json(rows);
});

app.get('/events/:type', async (req, res) => {
  logWithRequestId(req.requestId, `GET /events/${req.params.type}`);
  const { rows } = await db.query(
    'SELECT * FROM events WHERE event_type = $1 ORDER BY ledger DESC LIMIT 50',
    [req.params.type]
  );
  res.json(rows);
});

app.listen(PORT, () => console.log(`API listening on port ${PORT}`));

// ── Indexer ───────────────────────────────────────────────────────────────────

// Event types the indexer persists and exposes via the REST API. Events whose
// topic[0] is not listed here are ignored during polling.
const WATCHED_EVENTS = [
  'subscription_created',
  'payment_archived',
];

// Normalize a raw topic[0] value (string, Buffer, or ScVal-like object) into a
// canonical event type name.
function extractEventType(topic0) {
  if (topic0 == null) return 'unknown';
  let raw;
  if (typeof topic0 === 'string') {
    raw = topic0;
  } else if (typeof topic0.toString === 'function') {
    raw = topic0.toString();
  } else {
    raw = String(topic0);
  }
  return raw.trim().toLowerCase() || 'unknown';
}

function isWatchedEvent(type) {
  return WATCHED_EVENTS.includes(type);
}

async function getLastIndexedLedger() {
  const { rows } = await db.query('SELECT MAX(ledger) AS last FROM events');
  return rows[0].last || 0;
}

/**
 * Determine which ledger to resume polling from.
 *
 * If events already exist, resume right after the last indexed ledger
 * (normal incremental behavior). If the table is empty — i.e. this is the
 * indexer's first ever run — previously this fell through to ledger 1,
 * meaning every event emitted before the indexer's first start was never
 * backfilled (and ledger 1 is typically outside RPC retention anyway, so
 * the very first poll would just error out).
 *
 * This resolves that by honoring START_LEDGER on an empty table, so
 * operators can explicitly backfill from a known ledger (e.g. the
 * contract's deployment ledger).
 */
async function resolveStartLedger() {
  const lastIndexed = await getLastIndexedLedger();
  if (lastIndexed > 0) {
    return lastIndexed + 1;
  }
  if (START_LEDGER) {
    const parsed = Number(START_LEDGER);
    if (Number.isFinite(parsed) && parsed > 0) {
      console.log(`No prior events found. Backfilling from START_LEDGER=${parsed}`);
      return parsed;
    }
    console.warn(`Ignoring invalid START_LEDGER value: ${START_LEDGER}`);
  }
  return lastIndexed + 1;
}

async function saveEvent(event) {
  await db.query(
    `INSERT INTO events (ledger, tx_hash, contract_id, event_type, topics, value)
     VALUES ($1, $2, $3, $4, $5, $6)
     ON CONFLICT DO NOTHING`,
    [
      event.ledger,
      event.txHash,
      event.contractId,
      event.type,
      JSON.stringify(event.topic),
      JSON.stringify(event.value),
    ]
  );
}

// Minimal DDL for the payments table used by the soft-delete path below.
async function ensurePaymentsTable() {
  await db.query(
    `CREATE TABLE IF NOT EXISTS payments (
       order_id TEXT PRIMARY KEY,
       archived BOOLEAN NOT NULL DEFAULT false,
       archived_at TIMESTAMPTZ
     )`
  );
}

// Extract the order_id from a payment_archived event value. The value may be a
// plain string, a base64-encoded ScVal, or an object/array containing order_id.
function extractOrderId(value) {
  if (value == null) return null;
  if (typeof value === 'string') {
    try {
      const parsed = JSON.parse(value);
      if (parsed && typeof parsed === 'object') return extractOrderId(parsed);
    } catch (_) {
      // not JSON; fall through to treat as raw order id
    }
    return value;
  }
  if (Array.isArray(value)) {
    for (const item of value) {
      const id = extractOrderId(item);
      if (id != null) return id;
    }
    return null;
  }
  if (typeof value === 'object') {
    if (value.order_id != null) return String(value.order_id);
    if (value.orderId != null) return String(value.orderId);
    for (const key of Object.keys(value)) {
      const id = extractOrderId(value[key]);
      if (id != null) return id;
    }
  }
  return null;
}

async function handlePaymentArchived(event) {
  const orderId = extractOrderId(event.value);
  if (orderId == null) {
    console.warn('payment_archived event missing order_id', event.txHash);
    return;
  }
  const archivedAt = new Date();
  await db.query(
    `UPDATE payments SET archived = true, archived_at = $2 WHERE order_id = $1`,
    [orderId, archivedAt]
  );
}

/**
 * Cleanup job: delete events older than EVENTS_RETENTION_DAYS.
 * Runs periodically to prevent the events table from growing indefinitely.
 */
async function cleanupOldEvents() {
  if (shuttingDown) return;

  const retentionDays = Number(EVENTS_RETENTION_DAYS) || 90;
  const cleanupRequestId = crypto.randomUUID();

  try {
    logWithRequestId(cleanupRequestId, `Running cleanup job: deleting events older than ${retentionDays} days`);

    const result = await db.query(
      `DELETE FROM events WHERE created_at < NOW() - INTERVAL '1 day' * $1`,
      [retentionDays]
    );

    logWithRequestId(cleanupRequestId, `Cleanup job complete: deleted ${result.rowCount} event rows`);
  } catch (err) {
    logErrorWithRequestId(cleanupRequestId, 'Cleanup job error:', err.message);
  }
}

/**
 * Schedule periodic cleanup of old events.
 * Runs once per day at a fixed time (2 AM UTC approximation).
 */
function scheduleCleanupJob() {
  const CLEANUP_INTERVAL_MS = 24 * 60 * 60 * 1000; // Once per day
  setInterval(() => {
    cleanupOldEvents().catch(err => console.error('Scheduled cleanup error:', err.message));
  }, CLEANUP_INTERVAL_MS);

  // Run once at startup after a short delay
  setTimeout(() => {
    cleanupOldEvents().catch(err => console.error('Initial cleanup error:', err.message));
  }, 5000);
}

async function poll() {
  if (shuttingDown) return;

  const rpc = new SorobanRpc.Server(HORIZON_URL);
  const startLedger = await resolveStartLedger();

  const pollRequestId = crypto.randomUUID();
  logWithRequestId(pollRequestId, `Polling events from ledger ${startLedger} for contract ${CONTRACT_ID}`);

  try {
    const response = await rpc.getEvents({
      startLedger,
      filters: [{ type: 'contract', contractIds: [CONTRACT_ID] }],
      limit: 200,
    });

    for (const event of response.events) {
      if (shuttingDown) break;
      const type = extractEventType(event.topic?.[0]);
      if (!isWatchedEvent(type)) {
        continue;
      }
      const done = trackOperation();
      try {
        await saveEvent({
          ledger: event.ledger,
          txHash: event.txHash,
          contractId: event.contractId,
          type,
          topic: event.topic.map(t => t.toString()),
          value: event.value,
        });
      } finally {
        done();
      }
    }

    if (response.events.length) {
      logWithRequestId(pollRequestId, `Indexed ${response.events.length} events`);
    }
  } catch (err) {
    logErrorWithRequestId(pollRequestId, 'Poll error:', err.message);
    if (pollErrors.recordError()) {
      console.error(
        `[CRITICAL] Indexer poll failed ${pollErrors.count} consecutive times ` +
          `(threshold ${pollErrors.threshold}). Last error: ${err.message}`
      );
      if (EXIT_ON_POLL_FAILURE !== 'false') {
        console.error('[CRITICAL] Exiting so the orchestrator can restart the indexer.');
        await gracefulShutdownWithCode(1);
        return;
      }
      pollErrors.recordSuccess();
    }
  }

  if (shuttingDown) return;
  pollTimer = setTimeout(poll, 6000); // poll every ~1 ledger close
}

ensurePaymentsTable()
  .catch(err => console.error('Failed to ensure payments table:', err.message))
  .finally(() => {
    scheduleCleanupJob();
    poll();
  });
