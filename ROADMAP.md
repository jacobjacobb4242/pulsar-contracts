# Pulsar Roadmap

This document communicates planned features, priorities, and release milestones for contributors and users.

---

## v0.1 — Current (shipped)

**Theme:** Core payment infrastructure on Soroban Stellar.

### Acceptance Criteria
- [x] Merchant registry (register, deactivate, query)
- [x] Signed payments via ed25519 signature verification
- [x] Refund lifecycle (initiate → approve/reject → execute, 30-day window)
- [x] Multi-signature payments (N-of-N signers)
- [x] Cursor-based paginated payment history (merchant + payer views)
- [x] Global admin stats
- [x] CI pipeline (fmt, clippy, test, WASM build, audit)
- [x] Structured error registry and TypeScript SDK mapping

---

## v0.2 — Bug Fixes & DX

**Theme:** Stability, developer experience, and off-chain tooling.

### Acceptance Criteria
- [ ] Webhook / notification service for payment events (BE-002)
- [ ] Payer payment history UI with Freighter wallet connection (FE-002)
- [ ] All known bugs from v0.1 resolved
- [ ] SDK published to npm with full TypeScript types
- [ ] Integration test suite covering all contract entry-points
- [ ] Deployment guide expanded with mainnet instructions

---

## v1.0 — Production-Ready

**Theme:** Security audit, performance, and ecosystem readiness.

**Tracking:** [v1.0 Production Ready milestone](https://github.com/queenannaE/pulsar-contracts/milestones) ·
[release notes](CHANGELOG.md)

> Every item below should map to a GitHub issue assigned to the
> **v1.0 Production Ready** milestone. Link the issue next to the item when it
> is created, and tick the box only when the issue is closed. The milestone's
> progress bar is the source of truth for overall readiness; this file is the
> human-readable summary.

### Acceptance Criteria
- [ ] Independent security audit completed with findings addressed
- [ ] Gas / resource optimisation pass on all contract functions
- [ ] Mainnet deployment with verified contract address ([live checklist](https://github.com/queenannaE/pulsar-contracts/issues?q=is%3Aissue+label%3Amainnet-checklist))
- [ ] Full API documentation site (auto-generated from source)
- [ ] Merchant dashboard UI (registration, payment analytics, refund management)
- [ ] Rate limiting and abuse-prevention mechanisms
- [ ] Upgrade path documented and tested end-to-end

### Release tracking checklist

Complete before tagging `v1.0.0` (see [docs/VERSIONING.md](docs/VERSIONING.md) for the release process):

- [ ] All acceptance criteria above are checked and their issues closed
- [ ] The v1.0 Production Ready milestone has zero open issues (or each remaining one is explicitly deferred to a later milestone)
- [ ] `main` CI is green: fmt, clippy, tests, WASM build, `cargo audit`, licence header check
- [ ] Security audit report published in [docs/security-audit.md](docs/security-audit.md), with all high/critical findings fixed
- [ ] Mainnet contract address and WASM hash recorded in [docs/MAINNET_DEPLOYMENT.md](docs/MAINNET_DEPLOYMENT.md)
- [ ] Upgrade and rollback procedure rehearsed on testnet
- [ ] SDK and ABI versions aligned with the contract version
- [ ] [CHANGELOG.md](CHANGELOG.md) `[Unreleased]` section promoted to `[1.0.0]` and used as the GitHub release notes
- [ ] `v1.0.0` tag pushed and GitHub release published

---

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to pick up issues tied to these milestones.
