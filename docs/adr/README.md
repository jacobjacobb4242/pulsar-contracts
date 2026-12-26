# Architecture Decision Records

This directory contains Architecture Decision Records (ADRs) for key design
choices made in the Pulsar smart contract and supporting services.

ADRs capture *why* a decision was made — not just what was decided. They help
new contributors understand trade-offs and avoid re-litigating settled decisions.

## Index

| ADR | Title | Status |
|---|---|---|
| [ADR-0000](./0000-template.md) | Template | — |
| [ADR-0001](./0001-signature-scheme.md) | Use ed25519 for Payment Order Signature Verification | Accepted |
| [ADR-0002](./0002-storage-layout.md) | Per-Entity Storage Layout with Explicit Index Lists | Accepted |
| [ADR-0003](./0003-pagination-design.md) | Cursor-Based Pagination for Payment History Queries | Accepted |
| [ADR-0004](./0004-expires-at-no-expiry.md) | `expires_at = 0` as "never expires" sentinel | Accepted |
| [ADR-0005](./0005-analytics-and-reporting.md) | Analytics and Reporting Strategy | Accepted |
| [ADR-0006](./0006-payment-id-index-cap.md) | Cap Merchant/Payer Payment-ID Index at 10,000 Entries (SC-013) | Accepted |
| [ADR-0007](./0007-subscription-payment-model.md) | Subscription Payment Model | Accepted |
| [ADR-0008](./0008-ssr-seo-strategy.md) | SSR/SSG Strategy for SEO-Critical Pages | Accepted |
| [ADR-0008](./0008-whitelist-enforcement-model.md) | Merchant Whitelist Enforcement Model (SC-065) | Accepted |

## Modules excluded from the production architecture

These modules are compiled only with a non-default feature and are not part of
the deployed contract:

| Module | Feature | Purpose |
|---|---|---|
| `contracts/payment-processing-contract/src/webhook.rs` | `scaffold` | Reference model of webhook signing, retry, and delivery tracking. Production webhooks are handled by `services/webhook`. Tested in CI with `--all-features`. |

## Creating a new ADR

1. Copy [`0000-template.md`](./0000-template.md) to a new file named
   `NNNN-short-title.md` where `NNNN` is the next available number.
2. Fill in all sections. Set **Status** to `Proposed`.
3. Open a pull request. Once merged and accepted, update **Status** to `Accepted`.
4. Add the new ADR to the index table above.

## Statuses

| Status | Meaning |
|---|---|
| `Proposed` | Under discussion — not yet adopted |
| `Accepted` | Adopted and in effect |
| `Deprecated` | No longer relevant but kept for historical context |
| `Superseded by ADR-XXXX` | Replaced by a newer decision |
