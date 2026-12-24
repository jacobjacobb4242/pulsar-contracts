# Governance Process for Contract Parameter Changes

This document describes the governance process for changing admin-controlled contract parameters in this project. It exists so that users, integrators, and operators can understand **who may propose changes**, **how changes are reviewed**, **what approvals are required**, and **how and when changes are announced** before they take effect.

## Scope

The following contract parameters are admin-controlled and therefore subject to this process:

| Parameter | Description |
| --- | --- |
| **Cleanup period** | The interval after which expired or settled records may be cleaned up. |
| **Multisig expiry** | The validity window for pending multisig transactions before they expire. |
| **Refund window** | The period during which users may request a refund. |
| **Merchant tier** | Tier thresholds and associated merchant configuration. |
| **Token allowlist** | The set of tokens accepted by the contract. |

Any other parameter that can be changed by the admin key or multisig is also covered by this process. Emergency changes (e.g., disabling a compromised token) follow the same approval requirements but may use the expedited notice procedure described below.

## Roles

- **Proposer** — Anyone may propose a parameter change: maintainers, integrators, merchants, or community members. Proposals are submitted as an issue using the template below.
- **Reviewers** — Maintainers review proposals for correctness, security impact, and alignment with project goals. At least one maintainer must review and label the proposal.
- **Approvers** — Changes are executed by the admin multisig. Approval requires meeting the multisig threshold (see below).
- **Communications owner** — A maintainer is responsible for publishing announcements and updating documentation.

## Proposal Process

1. **Submit a proposal.** Open an issue titled `[Parameter Change] <parameter>: <current> → <proposed>` using the template in the [Parameter Change Proposal Template](#parameter-change-proposal-template) section. Include the parameter, current and proposed values, rationale, impact assessment, and rollout/notice plan.
2. **Discussion period.** The proposal remains open for public discussion for a minimum of **7 days** (see [Minimum Notice Period](#minimum-notice-period)). Reviewers and community members may comment, request changes, or raise objections.
3. **Review and decision.** Maintainers review the proposal and record a decision (accepted, rejected, or deferred) in the issue. Accepted proposals are labeled `approved` and assigned a target activation date.
4. **Approval and execution.** The change is submitted to the admin multisig. It is executed only after the required approvals are collected and the notice period has elapsed.
5. **Post-change verification.** After activation, the communications owner confirms the new value on-chain and posts a confirmation comment on the proposal issue.

## Required Approvals

All parameter changes must be approved by the admin multisig:

- **Standard changes:** require approval from a **majority of multisig signers** (i.e., more than half of the configured signers, and never fewer than the multisig's configured threshold).
- **Emergency changes** (e.g., removing a compromised token from the allowlist): require the same multisig threshold, but may be executed immediately, with a post-hoc announcement within **24 hours**.
- **Threshold changes to the multisig itself** require approval from **all current signers** and a minimum **14-day** notice period.

The exact signer set and threshold are defined in the deployment configuration and documented in the repository's deployment notes. Proposals must state the approvals obtained (signer identifiers or transaction references) before execution.

## Announcement Procedure

Before a change takes effect, it must be announced through the following channels:

1. **GitHub issue** — The proposal issue is updated with the final approved values and the scheduled activation date.
2. **Release notes / changelog** — The change is listed in the next release notes or a dedicated changelog entry.
3. **Repository documentation** — Any documentation describing the parameter (README, configuration docs, or this file) is updated in the same pull request or before activation.
4. **Community channels** — A summary is posted to the project's community channels (e.g., discussion forum, chat, or mailing list) at least **7 days** before activation for standard changes.

Announcements must include: the parameter name, current value, proposed value, rationale, impact on users/integrators, and the activation date.

## Minimum Notice Period

- **Standard changes:** minimum **7 days** between the announcement and activation.
- **Emergency changes:** no advance notice required, but a post-hoc announcement within **24 hours** of execution.
- **Multisig threshold changes:** minimum **14 days** notice.

The notice period begins when the announcement is published on the primary community channel and the proposal issue is updated. If a proposal is materially amended after announcement, the notice period restarts.

## Parameter Change Proposal Template

Copy the following template into a new issue when proposing a parameter change:

```markdown
# Parameter Change Proposal

## Summary
- **Parameter:** <name of parameter>
- **Current value:** <current on-chain value>
- **Proposed value:** <proposed value>
- **Target activation date:** <YYYY-MM-DD>

## Rationale
<Why is this change needed? What problem does it solve?>

## Impact Assessment
- **Users:** <how users are affected>
- **Integrators / merchants:** <how integrators or merchants are affected>
- **Security:** <any security considerations>
- **Compatibility:** <any breaking changes or migration steps>

## Rollout and Notice Plan
- **Announcement channels:** <GitHub issue, release notes, community channels>
- **Notice period:** <number of days; must be >= 7 for standard changes>
- **Rollback plan:** <how to revert if needed>

## Approvals
- **Multisig threshold required:** <e.g., 3 of 5>
- **Approvals obtained:**
  - [ ] Signer 1 — <tx ref / date>
  - [ ] Signer 2 — <tx ref / date>
  - [ ] Signer 3 — <tx ref / date>

## Checklist
- [ ] Proposal discussed for at least 7 days
- [ ] Maintainer review completed
- [ ] Documentation updated
- [ ] Announcement published
- [ ] Multisig approvals collected
- [ ] Post-change verification completed
```

## Related Documents

- [README](../README.md) — project overview and configuration
- [Security Policy](../SECURITY.md) — vulnerability reporting and security practices