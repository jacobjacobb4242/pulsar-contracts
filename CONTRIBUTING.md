# Contributing to Pulsar

Thank you for your interest in contributing! Pulsar is an open-source project and we welcome contributions of all kinds.

By participating in this project, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md).

## Getting Started

New to Stellar or Soroban? See the [Glossary](docs/GLOSSARY.md) for the terms used in this project.

1. Fork the repository and clone your fork.
2. Install prerequisites (see README).
3. Create a branch following the [branch naming convention](#branch-naming): `git checkout -b feat/123-short-description`.
4. Make your changes, add tests, and ensure everything passes.
5. Open a pull request against `main`.

## Development Setup

```bash
# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Add WASM target
rustup target add wasm32-unknown-unknown

# Run tests
cd contracts/payment-processing-contract
cargo test

# Build WASM
cargo build --target wasm32-unknown-unknown --release
```

## Pre-commit Hooks (DO-013)

A `.pre-commit-config.yaml` is provided at the repository root. It runs hooks
at two stages to catch issues as early as possible — **before** CI ever sees
your code:

| Stage | Hook | What it catches |
|---|---|---|
| `pre-commit` | `cargo fmt --check` | Unformatted Rust code |
| `pre-commit` | `cargo clippy -D warnings` | Lint warnings |
| `pre-push` | `cargo test --all-features --locked` | Failing tests |

### Installation

1. Install [pre-commit](https://pre-commit.com/#install):

   ```bash
   pip install pre-commit
   # or via Homebrew
   brew install pre-commit
   ```

2. Install **both** hook stages into your local clone (one-time setup):

   ```bash
   # Registers the pre-commit stage
   pre-commit install
   # Registers the pre-push stage
   pre-commit install --hook-type pre-push
   ```

   Or install both in one command:

   ```bash
   pre-commit install --install-hooks
   ```

3. The hooks run automatically on every `git commit` (fmt + clippy) and every
   `git push` (tests). To run all hooks manually against all files:

   ```bash
   pre-commit run --all-files
   # or for the push-stage hooks only:
   pre-commit run --hook-stage pre-push --all-files
   ```

> **Note:** The hooks require a working Rust toolchain with `rustfmt` and
> `clippy` components. Install them with:
> ```bash
> rustup component add rustfmt clippy
> ```

## IDE Setup

The repository ships with editor configuration so that code search, symbol
indexing, and formatting work out of the box. `rust-analyzer` provides code
search and symbol indexing across the Rust workspace (contracts and services),
so make sure it is enabled in your editor.

### VS Code

1. Open the repository root in VS Code.
2. When prompted, install the recommended extensions — they are listed in
   `.vscode/extensions.json`:
   - **rust-analyzer** (`rust-lang.rust-analyzer`) — language server, code
     search, and symbol indexing for the Rust workspace.
   - **Even Better TOML** (`tamasfe.even-better-toml`) — schema-aware TOML
     editing for `Cargo.toml` and config files.
   - **crates** (`seraydar.crates`) — inline dependency version hints and
     docs for crates in `Cargo.toml`.
3. The recommended rust-analyzer settings are committed in
   `.vscode/settings.json` and are applied automatically when you open the
   workspace. No manual configuration is required.

### JetBrains / RustRover

1. Open the repository root in RustRover (or IntelliJ IDEA with the Rust
   plugin).
2. The committed `.idea/` configuration is picked up automatically, including
   the Rust toolchain, formatting, and inspection settings.
3. If your local toolchain differs, adjust it under
   **Settings → Rust → Toolchain** — do not commit machine-specific paths.

## Code Standards

- **Formatting**: run `cargo fmt` before committing.
- **Linting**: run `cargo clippy -- -D warnings`; fix all warnings.
- **License headers**: all `.rs` files must start with `// SPDX-License-Identifier: MIT` (see [LICENSE_HEADERS.md](docs/LICENSE_HEADERS.md)).
- **Tests**: every new function must have at least one unit test.
- **No unsafe**: do not use `unsafe` blocks.
- **No std**: the contract crate is `#![no_std]`; keep it that way.

## Adding a Contract Function

Follow these steps when adding a new public entry-point to a Soroban
contract (e.g. `contracts/payment-processing-contract`):

1. **`types.rs`** — if the function introduces a new struct, enum, or
   storage-key variant, define it here first. Reuse existing types where
   possible.
2. **`storage.rs`** — add a small accessor pair (`get_x` / `set_x`) for any
   new piece of persistent state, following the existing pattern of one
   function per storage key. Call `storage::bump_instance_ttl(&env)` from
   the public entry-point, not from the accessor.
3. **`error.rs`** — if the function can fail in a new way, add a variant to
   `PaymentError` with the next free discriminant and a doc comment
   explaining when it's returned and how to avoid it.
4. **`lib.rs`** — add the `pub fn` to the `#[contractimpl]` block. Include:
   - a doc comment describing behaviour and linking any related issue tag
     (e.g. `SEC-009`, `MISC-XXX`),
   - an `# Errors` section listing every `PaymentError` variant it can
     return,
   - an admin check (`helper::require_multi_admin`) if the function mutates
     privileged state.
5. **`test.rs`** (or a dedicated `*_tests.rs` file for larger features) —
   add at least one success-path test and one failure-path test per new
   error variant. Reuse the `setup()`, `make_order()`, `admins()` helpers
   already defined near the top of `test.rs`.
6. **`docs/contract-abi.json`** — do **not** edit this file by hand. Regenerate
   it from the compiled contract so off-chain consumers can discover the new
   function:

   ```bash
   cd contracts/payment-processing-contract
   cargo build --target wasm32-unknown-unknown --release
   stellar contract inspect \
     --wasm target/wasm32-unknown-unknown/release/payment_processing_contract.wasm \
     --output json > ../../docs/contract-abi.json
   ```

   CI runs an ABI sync check that regenerates the ABI and fails the build if
   the committed `docs/contract-abi.json` differs from the generated output,
   so always commit the regenerated file alongside your contract change.
7. **SDK regeneration** — if `sdk/` is generated from the ABI, re-run its
   generation script (see `sdk/README.md`) so TypeScript/JS clients pick up
   the new method.

### Worked example: adding `set_merchant_tier`

Suppose we want admins to set a merchant's tier:

- `types.rs`: add `pub enum MerchantTier { Standard, Premium }` (if not
  already present).
- `storage.rs`: add `pub fn set_merchant_tier(env: &Env, merchant: &Address, tier: &MerchantTier)`
  and `pub fn get_merchant_tier(env: &Env, merchant: &Address) -> MerchantTier`.
- `error.rs`: add `MerchantNotFound = 72` if the merchant must already be
  registered and the lookup can fail.
- `lib.rs`: add
  ```rust
  pub fn set_merchant_tier(
      env: Env,
      admins: Vec<Address>,
      merchant: Address,
      tier: MerchantTier,
  ) -> Result<(), PaymentError> {
      storage::bump_instance_ttl(&env);
      helper::require_multi_admin(&env, admins)?;
      if !storage::merchant_exists(&env, &merchant) {
          return Err(PaymentError::MerchantNotFound);
      }
      storage::set_merchant_tier(&env, &merchant, &tier);
      Ok(())
  }
  ```
- `test.rs`: add `test_set_merchant_tier_success` and
  `test_set_merchant_tier_unknown_merchant_fails`.
- `docs/contract-abi.json`: regenerate it with `stellar contract inspect`
  (see step 6 above) so the `set_merchant_tier` entry with its parameter
  types is picked up automatically.
- Regenerate the SDK client so `client.setMerchantTier(...)` exists.

See the [README](README.md#contributing) for a link back to this guide.

## Adding / Updating a Translation

The frontend (`frontend/`) uses [`react-i18next`](https://react.i18next.com/)
for internationalisation. All translation strings live under
`frontend/src/locales/<lang>.json`, keyed by feature area
(e.g. `checkout.payNow`). `en.json` is the source of truth — every other
locale file must have the exact same key structure.

To add a new locale:

1. Copy `frontend/src/locales/en.json` to `frontend/src/locales/<lang>.json`
   and translate every value (never the keys).
2. Register the new locale's `resources` entry in
   `frontend/src/lib/i18n.ts`.
3. Do not remove or rename a key in `en.json` without updating it in every
   other locale file in the same PR — a missing key silently falls back to
   English via `fallbackLng`.

To add a new user-facing string in a component:

1. Add the key to `frontend/src/locales/en.json` (and translate it in the
   other locale files, or leave an English placeholder with a `// TODO`
   comment if you don't speak the target language).
2. In the component, call `const { t } = useTranslation();` and render
   `t("area.key")` instead of a hardcoded string.

## Branch Protection Rules

The `main` branch is protected with the following enforced settings:

| Rule | Setting |
|------|---------|
| Required approving reviews | At least **1** before merging |
| Dismiss stale reviews | Yes — a new push dismisses existing approvals |
| Required status checks | All CI jobs must pass (see list below) |
| Require branches to be up to date | Yes — branch must be up to date with `main` before merge |
| No direct pushes | All changes must arrive via a pull request |
| No force-pushes | `git push --force` to `main` is rejected |
| No branch deletion | `main` cannot be deleted |

### Required CI status checks

The following jobs in `.github/workflows/ci.yml` must all pass before merging:

- `test (stable)` — unit tests on stable Rust toolchain
- `test (1.79.0)` — unit tests on the declared MSRV
- `build` — WASM artifact compiles and passes the binary size gate
- `security-audit` — `cargo audit` reports no known vulnerabilities
- `deny` — `cargo deny check` (licence and duplicate-crate policy)
- `coverage` — line coverage must be at or above `COVERAGE_THRESHOLD` (default 80%); fails the job otherwise

### Coverage requirement

CI enforces a minimum line-coverage threshold. The `coverage` job fails (and
blocks the merge) when line coverage drops below the threshold, so PRs that
reduce coverage cannot be merged silently.

- The threshold is defined by the `COVERAGE_THRESHOLD` variable in
  `.github/workflows/ci.yml` and defaults to **80** (percent).
- To adjust the threshold, change the value of `COVERAGE_THRESHOLD` in the
  workflow's `env` block — no other edits are required.
- Before opening a PR, run the tests locally and add tests for any new code so
  coverage stays at or above the threshold.

### Why these rules exist

- **Required review**: ensures at least one other maintainer has read every
  change before it lands.
- **Up-to-date branch**: prevents a PR that passed CI from landing on a `main`
  that has since moved forward, which could re-introduce a regression.
- **No direct push / no force-push**: the `main` branch is the source of truth
  for contract deployments; every change must be traceable to a PR review.

These rules are enforced via GitHub branch protection settings. Contributors
cannot bypass them. Maintainers (repo admins) can view and edit the settings
at:
`https://github.com/queenannaE/pulsar-contracts/settings/branches`

### `develop` branch protection

The `develop` branch is used for pre-release integration and is protected with
the following enforced settings:

| Rule | Setting |
|------|---------|
| Required approving reviews | At least **1** before merging |
| Required status checks | All CI jobs must pass (see the list above) |
| No direct pushes | All changes must arrive via a pull request |
| No force-pushes | `git push --force` to `develop` is rejected |

Direct pushes and force-pushes to `develop` are prohibited so that no change
can bypass CI or review before it reaches the integration branch.

These rules are enforced via GitHub branch protection settings and must be
verified in the repository settings (Settings → Branches) at:
`https://github.com/queenannaE/pulsar-contracts/settings/branches`

## Tagging Convention

Release tags **must** follow [semantic versioning](https://semver.org/) in the
form `vMAJOR.MINOR.PATCH` — for example `v1.2.3`, `v0.1.0`, or `v2.0.0-rc.1`.

The release workflow (`.github/workflows/release.yml`) only triggers on tags
matching the pattern `v[0-9]+.[0-9]+.[0-9]+*`; any other tag (e.g. `test`,
`v1`, or `release-1.2.3`) will not produce a release. A CI job step also
validates the tag against this pattern before continuing, so a malformed tag
fails the workflow rather than producing an unorderable artifact.

```bash
# Correct
git tag v1.2.3
git push origin v1.2.3

# Incorrect — will not trigger a release
git tag test
git tag v1
```

## Recognizing Contributors

Pulsar uses the [all-contributors](https://allcontributors.org/) bot to
acknowledge everyone who contributes, no matter how small the contribution.
Contributors are listed in the [Contributors](README.md#contributors) section
of the README, which is generated from the `.all-contributorsrc` configuration
file at the repository root.

### Adding a contributor via the bot

Anyone can request recognition by commenting on a pull request or issue with
the bot command:

```
@all-contributors please add @username for code, doc, test
```

The bot opens a pull request that updates `.all-contributorsrc` and regenerates
the README table. A maintainer reviews and merges it.

### Adding a contributor locally

You can also update the list yourself with the
[all-contributors CLI](https://allcontributors.org/docs/en/cli/overview):

```bash
# Add a contributor with one or more contribution types
npx all-contributors-cli add <username> <type> [<type> ...]

# Regenerate the README contributors table from .all-contributorsrc
npx all-contributors-cli generate
```

Commit both the updated `.all-contributorsrc` and the regenerated `README.md`.

### Contribution type codes

Use one or more of the following codes when adding a contributor:

| Code | Meaning |
|---|---|
| `code` | Code contributions |
| `doc` | Documentation |
| `test` | Tests |
| `review` | Reviewing pull requests |
| `maintenance` | Repository maintenance |
| `design` | Design and UX |
| `bug` | Bug reports and triage |
| `ideas` | Ideas and feature proposals |
| `infra` | Infrastructure and CI |
| `tool` | Tooling |
| `translation` | Translations |
| `security` | Security work |
| `question` | Answering questions |
| `mentoring` | Mentoring contributors |
| `talk` | Talks and presentations |
| `blog` | Blog posts and articles |
| `example` | Examples and tutorials |

See the [all-contributors emoji key](https://allcontributors.org/docs/en/emoji-key)
for the full list of supported types.

## Pull Request Guidelines

- Keep PRs focused — one feature or fix per PR.
- Write a clear description of what changed and why.
- Reference any related issues with `Closes #<issue>`.
- All CI checks must pass before merging.

### PR Size Guidance

Large pull requests are hard to review and slow down the merge process. As a
rule of thumb, **keep PRs under 400 changed lines** (additions + deletions).
If a change is larger, split it into smaller, logically independent PRs that
can be reviewed and merged in sequence.

Every PR is automatically labelled by the PR size labeler workflow
(`.github/workflows/pr-size-labeler.yml`) based on its total changed lines:

| Label | Changed lines |
|---|---|
| `size/small` | 1–100 |
| `size/medium` | 101–250 |
| `size/large` | 251–400 |
| `size/xl` | 401+ |

PRs larger than **400 changed lines** receive an automated warning comment
asking the author to consider splitting the change. The warning is advisory —
it does not block merging — but reviewers may request a split before
approving.

### Automatic Reviewer Assignment

Reviewers are assigned automatically based on the paths touched by a PR via
[`.github/CODEOWNERS`](.github/CODEOWNERS). When you open a PR, GitHub requests
a review from the code owner(s) of the changed files. If your change spans
areas owned by different people, each of them will be requested. Keep this in
mind when scoping PRs: a focused PR touching one area is reviewed faster than
one that crosses many ownership boundaries.
=======

## Reporting Issues

Open a GitHub Issue with:
- A clear title and description.
- Steps to reproduce (for bugs).
- Expected vs actual behaviour.
- Rust / Stellar CLI version (`rustc --version`, `stellar --version`).

## Issue Triage

When an issue is opened a maintainer will triage it within the SLA window
below, applying one or more labels and setting a priority.

**Label taxonomy**

| Label | Usage |
|---|---|
| `needs-triage` | Added automatically to every new issue; removed once triaged. |
| `bug` | A defect in the code or documentation. |
| `enhancement` | A new feature or improvement. |
| `security` | Security-related issue; treated with elevated priority. |
| `documentation` | Docs improvements or corrections. |
| `question` | User questions or usage help. |
| `good first issue` | Well-scoped task suitable for new contributors. |
| `help wanted` | Ready for anyone to pick up; see the campaign below. |
| `wontfix` | Out of scope or intentionally not addressed. |
| `duplicate` | Duplicate of an existing open issue. |

**Triage process**

1. The [issue triage workflow](.github/workflows/issue-triage.yml) labels the new issue `needs-triage`.
2. A maintainer reads the issue and asks for clarifying information if needed.
3. The maintainer applies the relevant labels, assigns a priority (`P0` critical to `P3` low), and removes `needs-triage`.
4. For bugs, the maintainer attempts to reproduce the issue and records the result in a comment.
5. The issue is added to the project board or milestone if it will be actively worked.

**SLA for first response**

- Critical security issues: within **4 hours**.
- Other critical (`P0`) issues: within **48 hours**.
- All other issues: within **1 week**.

Every Monday the workflow pings the repository owner on issues that have been
`needs-triage` for more than 7 days.

**`help wanted` campaign**

The same weekly run adds `help wanted` to open, unassigned `good first issue`
items that have been triaged. To feed the campaign, maintainers label small,
well-scoped backlog issues `good first issue` during triage. Remove
`help wanted` when someone is assigned.

## Security Vulnerabilities

Do **not** open a public issue for security vulnerabilities. Use one of the
following private channels:

- **GitHub private security advisory (preferred):**
  https://github.com/queenannaE/pulsar-contracts/security/advisories/new
- **Email the maintainers:** euniceoyiefieo@gmail.com
  (subject line `[SECURITY] Pulsar — <short summary>`)

See [SECURITY.md](SECURITY.md) for the full disclosure policy, response SLA,
and the list of information to include in your report.

## Secret Rotation & Offboarding

Secrets such as `TESTNET_SECRET_KEY` and other CI credentials must be rotated
whenever a team member leaves the project or changes role, and on a regular
schedule regardless. The full procedure for each secret is documented in
[docs/SECRET_ROTATION.md](docs/SECRET_ROTATION.md).

**Offboarding checklist** (run when a maintainer or contributor with secret
access departs or changes role):

- [ ] Revoke the departing member's GitHub access (organisation membership,
      repository collaborator access, and any deploy keys or PATs they created).
- [ ] Rotate `TESTNET_SECRET_KEY` and any mainnet keys they had access to,
      following [docs/SECRET_ROTATION.md](docs/SECRET_ROTATION.md).
- [ ] Rotate any secrets shared via `.env` files (local or CI-provided) that
      the member could read.
- [ ] Record the rotation date and the person who performed it in the rotation
      log described in [docs/SECRET_ROTATION.md](docs/SECRET_ROTATION.md).

**Recommended schedule:** rotate all secrets **annually**, and additionally on
any role change, suspected compromise, or offboarding event.

## License

By contributing you agree that your contributions will be licensed under the [MIT License](LICENSE).

## Branch Naming

Every branch must reference the issue it implements so commits can be traced
back to their requirement. A CI check (`.github/workflows/branch-name.yml`)
rejects pull requests from non-conforming branches.

| Prefix | Format | Example |
|---|---|---|
| Feature | `feat/<issue-number>-short-description` | `feat/473-payment-history-sorting` |
| Bug fix | `fix/<issue-number>-short-description` | `fix/474-redact-payer-logs` |
| Docs / refactor / test / perf / ci | `<type>/<issue-number>-short-description` | `docs/475-branch-naming` |
| Chore (no issue required) | `chore/short-description` | `chore/bump-deps` |

Rules: lowercase, words separated by hyphens, no spaces. `dependabot/*` and
`release/vX.Y.Z` branches are exempt.

### PR title format

Use `<type>(<scope>): <summary> (#<issue>)`, e.g.
`fix(monitoring): redact payer addresses in logs (#474)`. The PR body must
contain `Closes #<issue>` for each issue it resolves.
