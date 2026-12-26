-- Migration 001: create webhooks table
-- Idempotent: safe to run multiple times.
-- Invoked from service startup (see src/db.ts) and via `npm run migrate`.

-- merchant_address is the PRIMARY KEY, so each merchant can have at most one
-- active webhook row. Re-registration must use an upsert
-- (INSERT ... ON CONFLICT (merchant_address) DO UPDATE) so the existing URL is
-- overwritten rather than a duplicate row being inserted.
CREATE TABLE IF NOT EXISTS webhooks (
    merchant_address TEXT PRIMARY KEY,
    url              TEXT NOT NULL,
    registered_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Append-only audit trail for DLQ replay operations (SEC-026).
-- Records who triggered a replay, when, and the outcome.
CREATE TABLE IF NOT EXISTS dlq_replay_audit (
    id            BIGSERIAL PRIMARY KEY,
    dlq_entry_id  TEXT NOT NULL,
    operator      TEXT NOT NULL,
    operator_type TEXT NOT NULL,
    replayed_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    outcome       TEXT NOT NULL,
    error_message TEXT
);

CREATE INDEX IF NOT EXISTS idx_dlq_replay_audit_entry
    ON dlq_replay_audit (dlq_entry_id, replayed_at DESC);