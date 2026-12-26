# ADR 0007: Cleanup of `MerchantStats` Storage on Merchant Deactivation

## Status

Accepted

## Date

2025-01-01

## Deciders

Smart Contract Team

## Context

`DataKey::MerchantStats(Address)` is written whenever a merchant's statistics are updated (e.g. on payment settlement). The entry is persisted in contract storage and its TTL is extended on each write so that active merchants retain their statistics indefinitely.

When a merchant is deactivated via `deactivate_merchant`, the `MerchantStats` entry is left untouched and its TTL continues to be bumped by any code path that touches merchant stats. For a high-volume contract with many deactivated merchants, this results in unbounded storage growth: entries for merchants that will never transact again remain live forever, consuming ledger storage and increasing rent costs for the contract.

This ADR records the design decision for cleaning up `MerchantStats` entries when a merchant is deactivated (issue #437, SC-069).

Two broad options were considered:

1. **Hard-delete** — remove `DataKey::MerchantStats(merchant)` from storage inside `deactivate_merchant`.
2. **Soft-delete** — keep the stats entry, but stop extending its TTL once the merchant is inactive, so the entry expires naturally after the standard TTL window (~1 year).

## Decision

We choose **soft-delete**: `MerchantStats` entries are **not** removed on deactivation. Instead, the TTL extension policy is changed so that `MerchantStats` TTL is only bumped for **active** merchants. Once a merchant is deactivated, its stats entry is no longer extended and will expire naturally after the standard TTL window (~1 year).

This is consistent with the SC-044 decision to preserve merchant statistics across deactivation periods (e.g. for temporary suspensions and reactivations).

### Implementation

- In the stats write path (wherever `DataKey::MerchantStats(merchant)` is persisted and its TTL extended), check the merchant's active status before extending the TTL.
- If the merchant is active, extend the TTL as before.
- If the merchant is inactive, write the updated stats value (if any) but do **not** extend the TTL, allowing the entry to expire naturally.
- `deactivate_merchant` itself does not delete `MerchantStats`; it only flips the merchant's active flag. Subsequent stats writes for that merchant will no longer bump the TTL.

### Test

Add a test that:

1. Registers and activates a merchant, records some stats, and asserts the `MerchantStats` entry exists with an extended TTL.
2. Deactivates the merchant.
3. Performs a stats write (or advances the ledger) and asserts that the `MerchantStats` TTL is **not** extended for the inactive merchant.
4. Advances the ledger past the TTL window and asserts the `MerchantStats` entry has expired (is no longer present in storage).

## Rationale

- **Auditable history**: Merchant statistics are used for reporting, refunds, and dispute resolution. Hard-deleting them on deactivation destroys historical data that may still be needed after a merchant is deactivated (e.g. for refunds on past payments or for off-chain reconciliation).
- **Consistency with SC-044**: SC-044 established that merchant stats should be preserved across deactivation periods. Hard-delete would contradict that decision and break reactivation flows where a merchant is temporarily suspended and later reactivated.
- **Bounded storage growth**: By stopping TTL extension for inactive merchants, entries expire naturally after ~1 year. This bounds storage growth without an explicit deletion path and without risking data loss for recently deactivated merchants.
- **Simplicity**: No new deletion code path, no risk of deleting stats for a merchant that is reactivated shortly after deactivation, and no need to coordinate deletion with in-flight refunds or reports.

## Alternatives Considered

### Hard-delete in `deactivate_merchant`

- **Pros**: Reclaims storage immediately; simplest storage footprint.
- **Cons**: Destroys historical stats, breaking refund/report integrity for past transactions; contradicts SC-044; risky if a merchant is reactivated (stats lost); requires careful handling of in-flight refunds and off-chain consumers.
- **Why rejected**: The data loss and inconsistency with SC-044 outweigh the storage savings, especially since soft-delete already bounds growth via natural expiry.

### Soft-delete with immediate TTL shrink

- **Pros**: Faster reclamation than waiting for natural expiry.
- **Cons**: More complex; requires setting a short TTL on deactivation, which could expire stats too soon for refunds/reports; interacts poorly with reactivation.
- **Why rejected**: Natural expiry after the standard window is simpler and safer.

### Do nothing

- **Pros**: No code change.
- **Cons**: Unbounded storage growth for deactivated merchants; the issue this ADR addresses.
- **Why rejected**: Does not satisfy the acceptance criteria.

## Consequences

- `MerchantStats` entries for deactivated merchants remain readable for up to ~1 year after deactivation, then expire automatically.
- Storage growth is bounded: inactive merchants no longer accumulate unbounded TTL extensions.
- Reactivation within the TTL window preserves stats; reactivation after expiry starts with fresh stats (acceptable, as the merchant was inactive for over a year).
- Any code path that writes `MerchantStats` must check merchant active status before extending TTL; this check must be covered by tests.
- Off-chain consumers reading stats for long-deactivated merchants must handle missing entries after expiry.

## References

- Issue #437 (SC-069): `MerchantStats` per-merchant storage is never cleaned up when a merchant is deactivated
- SC-044: Preserve merchant statistics across deactivation periods
- `docs/adr/0000-template.md`