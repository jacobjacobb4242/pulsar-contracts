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