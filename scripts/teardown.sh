#!/usr/bin/env bash
#
# scripts/teardown.sh
#
# Idempotent cleanup script for local development data created by scripts/seed.sh.
#
# Removes all seeded records (merchants, payments and refunds identified by the
# ORDER_SEED_ / REFUND_SEED_ prefixes) from the local database and from contract
# storage. Running this script on an already-clean state exits successfully.
#
# Usage:
#   ./scripts/teardown.sh [--dry-run] [--verbose]
#
# Environment:
#   Uses the same configuration as scripts/seed.sh (see SEEDING_GUIDE.md).
#   CONTRACT_ID may be provided via environment or config file; when absent the
#   contract storage cleanup step is skipped gracefully.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

DRY_RUN=false
VERBOSE=false

log() {
  printf '[teardown] %s\n' "$*"
}

vlog() {
  if [[ "${VERBOSE}" == "true" ]]; then
    printf '[teardown][debug] %s\n' "$*"
  fi
}

warn() {
  printf '[teardown][warn] %s\n' "$*" >&2
}

die() {
  printf '[teardown][error] %s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Usage: scripts/teardown.sh [options]

Removes all data seeded by scripts/seed.sh from the local database and
contract storage. Safe to run repeatedly.

Options:
  --dry-run     Show what would be removed without deleting anything
  --verbose     Enable verbose logging
  -h, --help    Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      DRY_RUN=true
      shift
      ;;
    --verbose|-v)
      VERBOSE=true
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "Unknown option: $1 (use --help for usage)"
      ;;
  esac
done

# ---------------------------------------------------------------------------
# Configuration loading (mirrors scripts/seed.sh)
# ---------------------------------------------------------------------------

ENV_FILE="${ENV_FILE:-${PROJECT_ROOT}/.env}"
if [[ -f "${ENV_FILE}" ]]; then
  vlog "Loading environment from ${ENV_FILE}"
  set -a
  # shellcheck disable=SC1090
  source "${ENV_FILE}"
  set +a
fi

# Defaults, overridable via environment / .env
DATABASE_URL="${DATABASE_URL:-postgres://postgres:postgres@localhost:5432/app_dev}"
CONTRACT_ID="${CONTRACT_ID:-}"
NETWORK="${NETWORK:-local}"
STORAGE_PATH="${STORAGE_PATH:-${PROJECT_ROOT}/.soroban/storage}"

# Seed identifier prefixes used by scripts/seed.sh
ORDER_PREFIX="${ORDER_PREFIX:-ORDER_SEED_}"
REFUND_PREFIX="${REFUND_PREFIX:-REFUND_SEED_}"

vlog "DATABASE_URL=${DATABASE_URL}"
vlog "CONTRACT_ID=${CONTRACT_ID:-<unset>}"
vlog "NETWORK=${NETWORK}"
vlog "STORAGE_PATH=${STORAGE_PATH}"

# ---------------------------------------------------------------------------
# Database cleanup
# ---------------------------------------------------------------------------

db_available() {
  command -v psql >/dev/null 2>&1 || return 1
  psql "${DATABASE_URL}" -c 'SELECT 1' >/dev/null 2>&1
}

clean_database() {
  if ! command -v psql >/dev/null 2>&1; then
    warn "psql not found; skipping database cleanup"
    return 0
  fi

  if ! db_available; then
    warn "Database not reachable at configured DATABASE_URL; skipping database cleanup"
    return 0
  fi

  log "Cleaning seeded data from database"

  local refund_count order_count merchant_count

  refund_count="$(psql "${DATABASE_URL}" -tAc \
    "SELECT COUNT(*) FROM refunds WHERE identifier LIKE '${REFUND_PREFIX}%';" 2>/dev/null || echo 0)"
  order_count="$(psql "${DATABASE_URL}" -tAc \
    "SELECT COUNT(*) FROM payments WHERE order_id LIKE '${ORDER_PREFIX}%';" 2>/dev/null || echo 0)"
  merchant_count="$(psql "${DATABASE_URL}" -tAc \
    "SELECT COUNT(*) FROM merchants WHERE identifier LIKE '${ORDER_PREFIX}%';" 2>/dev/null || echo 0)"

  log "Found ${refund_count} seeded refund(s), ${order_count} seeded payment(s), ${merchant_count} seeded merchant(s)"

  if [[ "${DRY_RUN}" == "true" ]]; then
    log "Dry run enabled; no database rows deleted"
    return 0
  fi

  # Delete children before parents to respect foreign keys.
  psql "${DATABASE_URL}" -v ON_ERROR_STOP=1 -q <<SQL
BEGIN;
DELETE FROM refunds WHERE identifier LIKE '${REFUND_PREFIX}%';
DELETE FROM payments WHERE order_id LIKE '${ORDER_PREFIX}%';
DELETE FROM merchants WHERE identifier LIKE '${ORDER_PREFIX}%';
COMMIT;
SQL

  log "Database cleanup complete"
}

# ---------------------------------------------------------------------------
# Contract storage cleanup
# ---------------------------------------------------------------------------

clean_contract_storage() {
  if [[ -z "${CONTRACT_ID}" ]]; then
    warn "CONTRACT_ID is not set; skipping contract storage cleanup"
    return 0
  fi

  if [[ "${DRY_RUN}" == "true" ]]; then
    log "Dry run enabled; skipping contract storage cleanup for ${CONTRACT_ID}"
    return 0
  fi

  log "Cleaning seeded contract storage for contract ${CONTRACT_ID}"

  # Prefer the Soroban CLI when available.
  if command -v soroban >/dev/null 2>&1; then
    local removed=0
    while IFS= read -r key; do
      [[ -z "${key}" ]] && continue
      vlog "Removing contract storage key: ${key}"
      if soroban contract storage --id "${CONTRACT_ID}" --network "${NETWORK}" \
        remove --key "${key}" >/dev/null 2>&1; then
        removed=$((removed + 1))
      else
        vlog "Key not present or already removed: ${key}"
      fi
    done < <(soroban contract storage --id "${CONTRACT_ID}" --network "${NETWORK}" \
      list 2>/dev/null | grep -E "${ORDER_PREFIX}|${REFUND_PREFIX}" || true)

    log "Removed ${removed} seeded contract storage key(s)"
    return 0
  fi

  # Fall back to local storage directory when the CLI is unavailable.
  if [[ -d "${STORAGE_PATH}" ]]; then
    local removed=0
    while IFS= read -r file; do
      [[ -z "${file}" ]] && continue
      vlog "Removing storage file: ${file}"
      rm -f "${file}"
      removed=$((removed + 1))
    done < <(find "${STORAGE_PATH}" -type f \
      \( -name "${ORDER_PREFIX}*" -o -name "${REFUND_PREFIX}*" \) 2>/dev/null || true)

    log "Removed ${removed} seeded storage file(s)"
    return 0
  fi

  warn "Neither soroban CLI nor local storage directory (${STORAGE_PATH}) available; skipping contract storage cleanup"
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

main() {
  log "Starting teardown (dry-run=${DRY_RUN})"

  clean_database
  clean_contract_storage

  log "Teardown complete"
}

main "$@"