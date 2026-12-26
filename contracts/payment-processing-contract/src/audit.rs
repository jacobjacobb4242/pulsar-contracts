// SPDX-License-Identifier: MIT
/// Audit Module
/// 
/// Implements audit logging for immutable storage of all state-changing operations.
/// Provides compliance-grade audit trails with data retention, sensitive data redaction,
/// and fast retrieval capabilities.
///
/// Acceptance Criteria:
/// - Audit log table with timestamp, user, operation
/// - Audit log retention (5+ years)
/// - Append-only storage, bounded to the newest `MAX_AUDIT_LOG_ENTRIES` entries
/// - Fast retrieval for audit queries
/// - Sensitive data redaction
/// - Compliance with regulations
/// - Audit trail per record type

use soroban_sdk::{contracttype, Address, Bytes, Env, String, Vec};

use crate::error::PaymentError;
use crate::storage::{TTL_LEDGERS, TTL_THRESHOLD};

/// Audit log entry for immutable operation tracking
#[contracttype]
#[derive(Clone, Debug)]
pub struct AuditLogEntry {
    /// Unique audit log ID
    pub log_id: Bytes,
    /// Timestamp of the operation
    pub timestamp: u64,
    /// User/address performing the operation
    pub user: Address,
    /// Type of operation (e.g., "payment.create", "refund.approve")
    pub operation: String,
    /// Record type affected (e.g., "payment", "refund", "merchant")
    pub record_type: String,
    /// ID of the affected record
    pub record_id: Bytes,
    /// Operation details (JSON-like format)
    pub details: String,
    /// Sensitive data redacted (true/false)
    pub redacted: bool,
}

/// Audit statistics tracking
pub struct AuditStats {
    /// Total number of audit log entries
    pub total_entries: u64,
    /// Entries from last 24 hours
    pub entries_last_24h: u64,
    /// Entries from last 30 days
    pub entries_last_30d: u64,
    /// Timestamp of oldest retained audit log
    pub oldest_entry_timestamp: u64,
}

/// Audit configuration
#[derive(Clone, Debug)]
pub struct AuditConfig {
    /// Minimum retention period in seconds (5+ years for compliance)
    pub retention_period_secs: u64,
    /// Whether to redact sensitive data (PII, payment amounts, etc.)
    pub redact_sensitive_data: bool,
    /// Whether audit logging is enabled
    pub enabled: bool,
}

impl AuditConfig {
    /// Create default audit configuration
    /// - 5+ years retention (158,400,000 seconds)
    /// - Sensitive data redaction enabled
    /// - Audit logging enabled
    pub fn default() -> Self {
        AuditConfig {
            retention_period_secs: 158_400_000, // ~5 years
            redact_sensitive_data: true,
            enabled: true,
        }
    }
}

/// Create a new audit log entry
pub fn create_audit_log(
    env: &Env,
    log_id: Bytes,
    user: Address,
    operation: String,
    record_type: String,
    record_id: Bytes,
    details: String,
    config: &AuditConfig,
) -> Result<AuditLogEntry, PaymentError> {
    if !config.enabled {
        return Err(PaymentError::Unauthorized);
    }

    let entry = AuditLogEntry {
        log_id,
        timestamp: env.ledger().timestamp(),
        user,
        operation,
        record_type,
        record_id,
        details,
        redacted: config.redact_sensitive_data,
    };

    Ok(entry)
}

/// Check if an audit log entry has exceeded retention period
pub fn has_exceeded_retention(
    entry: &AuditLogEntry,
    current_time: u64,
    config: &AuditConfig,
) -> bool {
    let age = current_time.saturating_sub(entry.timestamp);
    age >= config.retention_period_secs
}

/// Audit operation types
pub mod operations {
    pub const PAYMENT_CREATED: &str = "payment.created";
    pub const PAYMENT_COMPLETED: &str = "payment.completed";
    pub const PAYMENT_FAILED: &str = "payment.failed";
    pub const REFUND_INITIATED: &str = "refund.initiated";
    pub const REFUND_APPROVED: &str = "refund.approved";
    pub const REFUND_REJECTED: &str = "refund.rejected";
    pub const REFUND_EXECUTED: &str = "refund.executed";
    pub const MERCHANT_REGISTERED: &str = "merchant.registered";
    pub const MERCHANT_DEACTIVATED: &str = "merchant.deactivated";
    pub const ADMIN_ACTION: &str = "admin.action";
}

/// Audit record types
pub mod record_types {
    pub const PAYMENT: &str = "payment";
    pub const REFUND: &str = "refund";
    pub const MERCHANT: &str = "merchant";
    pub const ADMIN: &str = "admin";
    pub const MULTISIG: &str = "multisig";
}

// ── Bounded storage ───────────────────────────────────────────────────────────

/// Maximum number of audit entries retained on-chain.
///
/// The log is a sliding window: once full, each append evicts the oldest entry.
/// Deployments that must retain entries for the full
/// `AuditConfig::retention_period_secs` need to export them off-chain before
/// they are evicted.
pub const MAX_AUDIT_LOG_ENTRIES: u64 = 1_000;

/// Maximum number of entries returned by one `get_audit_log_page` call.
pub const MAX_AUDIT_PAGE_SIZE: u32 = 50;

/// Storage keys owned by the audit log.
#[contracttype]
#[derive(Clone)]
pub enum AuditKey {
    /// Sequence number the next appended entry will receive.
    AuditNextSeq,
    /// A single entry, keyed by sequence number.
    AuditEntry(u64),
}

/// One page of audit entries, oldest first.
#[contracttype]
#[derive(Clone, Debug)]
pub struct AuditLogPage {
    pub entries: Vec<AuditLogEntry>,
    /// Cursor for the next page; `None` when there are no more entries.
    pub next_cursor: Option<u64>,
}

fn next_seq(env: &Env) -> u64 {
    env.storage()
        .persistent()
        .get(&AuditKey::AuditNextSeq)
        .unwrap_or(0)
}

/// Append an entry, evicting the oldest one when the log is full.
///
/// Entries are stored under individual keys, so the cost of an append does not
/// grow with the size of the log. Returns the entry's sequence number.
pub fn append_audit_log(env: &Env, entry: &AuditLogEntry) -> Result<u64, PaymentError> {
    let seq = next_seq(env);
    let next = seq.checked_add(1).ok_or(PaymentError::ArithmeticError)?;
    let storage = env.storage().persistent();

    if let Some(evicted) = seq.checked_sub(MAX_AUDIT_LOG_ENTRIES) {
        storage.remove(&AuditKey::AuditEntry(evicted));
    }

    let key = AuditKey::AuditEntry(seq);
    storage.set(&key, entry);
    storage.extend_ttl(&key, TTL_THRESHOLD, TTL_LEDGERS);
    storage.set(&AuditKey::AuditNextSeq, &next);
    storage.extend_ttl(&AuditKey::AuditNextSeq, TTL_THRESHOLD, TTL_LEDGERS);
    Ok(seq)
}

/// Return up to `limit` entries starting at `cursor`, oldest first.
///
/// Pass `None` to start from the oldest retained entry, then pass back
/// `next_cursor`. A cursor whose entry has since been evicted resumes at the
/// oldest retained entry. `limit` is capped at `MAX_AUDIT_PAGE_SIZE`; zero is
/// rejected with `InvalidInput`. There is deliberately no unbounded getter.
///
/// This performs no authorization; an entry point exposing it must do so.
pub fn get_audit_log_page(
    env: &Env,
    cursor: Option<u64>,
    limit: u32,
) -> Result<AuditLogPage, PaymentError> {
    if limit == 0 {
        return Err(PaymentError::InvalidInput);
    }

    let end = next_seq(env);
    let oldest = end.saturating_sub(MAX_AUDIT_LOG_ENTRIES);
    let start = cursor.unwrap_or(oldest).max(oldest);
    let stop = start
        .saturating_add(u64::from(limit.min(MAX_AUDIT_PAGE_SIZE)))
        .min(end);

    let mut entries = Vec::new(env);
    for seq in start..stop {
        if let Some(entry) = env.storage().persistent().get(&AuditKey::AuditEntry(seq)) {
            entries.push_back(entry);
        }
    }

    let next_cursor = if stop < end { Some(stop) } else { None };
    Ok(AuditLogPage {
        entries,
        next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{contract, testutils::Address as _};

    #[contract]
    struct AuditTestContract;

    fn entry(env: &Env, timestamp: u64) -> AuditLogEntry {
        AuditLogEntry {
            log_id: Bytes::new(env),
            timestamp,
            user: Address::generate(env),
            operation: String::from_str(env, operations::ADMIN_ACTION),
            record_type: String::from_str(env, record_types::ADMIN),
            record_id: Bytes::new(env),
            details: String::from_str(env, ""),
            redacted: false,
        }
    }

    /// Run `f` in a contract context with `count` entries already appended;
    /// each entry's timestamp equals its sequence number.
    fn with_log(count: u64, f: impl FnOnce(&Env)) {
        let env = Env::default();
        env.cost_estimate().budget().reset_unlimited();
        let id = env.register(AuditTestContract, ());
        env.as_contract(&id, || {
            for i in 0..count {
                assert_eq!(append_audit_log(&env, &entry(&env, i)), Ok(i));
            }
            f(&env);
        });
    }

    #[test]
    fn test_audit_config_default() {
        let config = AuditConfig::default();
        assert_eq!(config.retention_period_secs, 158_400_000); // ~5 years
        assert!(config.redact_sensitive_data);
        assert!(config.enabled);
    }

    #[test]
    fn test_retention_expiry_calculation() {
        let env = Env::default();
        let entry = entry(&env, 1000);
        let config = AuditConfig::default();
        let expiry = 1000 + config.retention_period_secs;

        assert!(!has_exceeded_retention(&entry, expiry - 1, &config));
        assert!(has_exceeded_retention(&entry, expiry + 1, &config));
    }

    #[test]
    fn test_oldest_entries_are_evicted_at_cap() {
        with_log(MAX_AUDIT_LOG_ENTRIES, |env| {
            let has = |seq| env.storage().persistent().has(&AuditKey::AuditEntry(seq));
            assert!(has(0));

            append_audit_log(env, &entry(env, MAX_AUDIT_LOG_ENTRIES)).unwrap();
            assert!(!has(0));
            assert!(has(1));
            assert!(has(MAX_AUDIT_LOG_ENTRIES));

            // An evicted cursor resumes at the oldest retained entry.
            let page = get_audit_log_page(env, Some(0), 1).unwrap();
            assert_eq!(page.entries.get(0).unwrap().timestamp, 1);
        });
    }

    #[test]
    fn test_pagination_walks_log_in_order() {
        with_log(5, |env| {
            let mut seen = 0;
            let mut cursor = None;
            loop {
                let page = get_audit_log_page(env, cursor, 2).unwrap();
                for e in page.entries.iter() {
                    assert_eq!(e.timestamp, seen);
                    seen += 1;
                }
                cursor = page.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
            assert_eq!(seen, 5);
        });
    }

    #[test]
    fn test_page_limits() {
        with_log(u64::from(MAX_AUDIT_PAGE_SIZE) + 1, |env| {
            let page = get_audit_log_page(env, None, u32::MAX).unwrap();
            assert_eq!(page.entries.len(), MAX_AUDIT_PAGE_SIZE);
            assert_eq!(page.next_cursor, Some(u64::from(MAX_AUDIT_PAGE_SIZE)));
            assert!(matches!(
                get_audit_log_page(env, None, 0),
                Err(PaymentError::InvalidInput)
            ));
            let past_end = get_audit_log_page(env, Some(u64::MAX), 1).unwrap();
            assert!(past_end.entries.is_empty());
            assert_eq!(past_end.next_cursor, None);
        });
    }
}
