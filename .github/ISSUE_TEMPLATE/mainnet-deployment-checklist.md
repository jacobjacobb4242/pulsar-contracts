---
name: Mainnet deployment checklist
about: Live status of the mainnet pre-deployment requirements (maintainers only)
title: "Mainnet deployment checklist: vX.Y.Z"
labels: mainnet-checklist
---

Details for each item: `docs/MAINNET_DEPLOYMENT.md`.

**Release / commit:** <!-- tag and full SHA -->

Replace every `@OWNER` with the responsible team member. Close this issue as
completed only when every box is ticked; the Mainnet Gate workflow checks this.

- [ ] Security audit / review completed (`docs/security-audit.md`) (`@OWNER`)
- [ ] CI is green on the exact commit being deployed (`@OWNER`)
- [ ] Admin key(s) generated on operator-controlled hardware (`@OWNER`)
- [ ] Admin multi-sig signers and threshold decided (`@OWNER`)
- [ ] Secret keys stored in a secrets manager or hardware wallet (`@OWNER`)
- [ ] Funding account sized for real base reserves and fees (`@OWNER`)
- [ ] Token allowlist / merchant whitelist mode decided (`@OWNER`)
- [ ] Rollback / pause plan and key holders confirmed (`@OWNER`)
- [ ] Location for recording contract ID and WASM hash agreed (`@OWNER`)
