# Versioning Policy

Pulsar Contract follows [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html)
(`MAJOR.MINOR.PATCH`).

## Version increments

| Increment | When to use |
|-----------|-------------|
| **MAJOR** | Breaking ABI change — any change to public function signatures, removed functions, or changed `#[contracttype]` layouts that would break existing callers or stored data. |
| **MINOR** | Backwards-compatible new functionality — new public functions, new optional parameters, new event topics, or new storage keys that do not affect existing callers. |
| **PATCH** | Backwards-compatible bug fixes, documentation updates, internal refactors, or dependency bumps that do not change the public ABI. |

## Release process

1. Decide the new version number using the table above.
2. Update the version field in `contracts/payment-processing-contract/Cargo.toml`:
   ```toml
   [package]
   version = "x.y.z"
   ```
3. Add a new `## [x.y.z] - YYYY-MM-DD` section at the top of [CHANGELOG.md](../CHANGELOG.md)
   describing all changes under the standard headings (`Added`, `Changed`, `Deprecated`,
   `Removed`, `Fixed`, `Security`).
4. Add a migration guide at `docs/migrations/v<previous>-to-v<current>.md` (see
   [Migration guides](#migration-guides) below).
5. Commit with message `chore(release): bump version to x.y.z`.
6. Push the commit and open a pull request against `main`.
7. Once the PR is merged, CI (`release.yml`) automatically:
   - Reads the version from `Cargo.toml`.
   - Checks whether a `v<x.y.z>` tag already exists.
   - Creates the tag and a GitHub Release with release notes extracted from `CHANGELOG.md`.
   - The CI `release` job in `ci.yml` also builds the WASM binary and uploads it—along
     with its SHA-256 checksum—to the GitHub Release as permanent assets.

## Migration guides

Every version bump must ship a migration guide so that integrators know exactly what
changed between two releases. The guide lives at:

```text
docs/migrations/v<previous>-to-v<current>.md
```

For example, the upgrade from `0.1` to `0.2` is documented in
[docs/migrations/v0.1-to-v0.2.md](migrations/v0.1-to-v0.2.md).

Each guide must follow the structure defined in
[docs/migrations/TEMPLATE.md](migrations/TEMPLATE.md) and cover, at a minimum:

- New, renamed, or removed storage keys.
- Changed entry-point signatures (parameters, return types, authorization).
- New or changed error codes.
- Recommended step-by-step migration procedure, including whether a data migration
  is required.

The migration guide must be linked from the corresponding `CHANGELOG.md` entry and
from this document.

> **CI enforcement:** the `migration-guide` check in `ci.yml` verifies that a guide
> exists for the version bump introduced by a pull request. A release PR that bumps
> the version in `Cargo.toml` without adding the matching
> `docs/migrations/v<previous>-to-v<current>.md` file will fail CI.

## On-chain contract version

The contract stores its own version in persistent storage under the
`ContractVersion` key. It is initialised to `1` by `set_admin` and must be bumped
every time the deployed WASM is replaced, so that off-chain tools can detect that
a migration has occurred.

### Upgrading the contract

Use the admin-only `upgrade_contract` function:

```rust
pub fn upgrade_contract(env: Env, new_wasm_hash: BytesN<32>) -> u32
```

It performs the following steps atomically:

1. Requires authorization from the stored admin address.
2. Reads the current on-chain version (defaulting to `1` if unset).
3. Computes the new version as `old_version + 1`.
4. Persists the new version under the `ContractVersion` key.
5. Replaces the contract WASM with `new_wasm_hash`.
6. Emits a `contract_upgraded` event carrying the old and new versions.

The function returns the new version number.

> **Note:** the on-chain version is a monotonically increasing counter, not the
> semver string from `Cargo.toml`. Keep the two in sync manually: when you cut a
> release, record the mapping between the semver tag and the on-chain counter in
> the release notes.

### `contract_upgraded` event

The event is published with the topic `contract_upgraded` and the payload
`(old_version, new_version)`:

```text
topics: ["contract_upgraded"]
data:   (u32, u32)   // (old_version, new_version)
```

### Recommended workflow for off-chain tools

1. Before interacting with the contract, read the stored `ContractVersion`.
2. Cache the value alongside any cached ABI or decoded state.
3. Subscribe to the `contract_upgraded` event (or poll the version) and compare
   the observed version with the cached one.
4. If the version has increased, refresh the ABI, re-fetch any cached state, and
   re-run any pending migrations before submitting further transactions.

Because the version is bumped in the same invocation that swaps the WASM, a
version change observed by a client always implies the code has changed.

## REST API versioning

The HTTP API exposed by the backend is versioned independently of the contract
semver and the on-chain `ContractVersion` counter.

### URL prefix

Every REST route is prefixed with the API version:

```text
/api/v1/contracts
/api/v1/contracts/{id}
/api/v1/events
```

The version segment is mandatory. Unversioned paths (e.g. `/api/contracts`) are
not supported and must not be added.

### Meta endpoint

`GET /api` returns the list of supported versions together with their status and
deprecation dates, so integrators can discover the current version
programmatically:

```json
{
  "current": "v1",
  "versions": [
    {
      "version": "v1",
      "status": "stable",
      "released": "2024-01-01",
      "deprecated": null,
      "sunset": null
    }
  ]
}
```

When a new major version is introduced, its entry is added with
`"status": "stable"` and the previous version is marked `"status": "deprecated"`
with concrete `deprecated` and `sunset` dates.

### Overlap period

When `v2` is introduced, `v1` and `v2` are served **simultaneously for a
6-month overlap period**:

1. `v2` is released and listed as `current` in `GET /api`.
2. `v1` is marked `deprecated` on the release date of `v2`.
3. `v1` remains fully functional for 6 months; its `sunset` date is the release
   date of `v2` plus 6 months.
4. After the sunset date, `v1` routes are removed and requests to them return
   `410 Gone` with a pointer to the meta endpoint.

Breaking changes are only ever made in a new major version; within a version,
changes must be backwards compatible (additive fields, new optional parameters).

### Deprecation dates

Deprecation and sunset dates are published in `GET /api` and in the API
reference docs. Deprecated versions emit a `Deprecation` response header and a
`Sunset` header (HTTP-date format) on every response:

```text
Deprecation: true
Sunset: Sat, 01 Jul 2025 00:00:00 GMT
```

### Documentation and tests

- All API reference docs and example code must use the `/api/v1/` prefix.
- Integration tests cover the versioned endpoints, the `/api` meta endpoint, and
  the simultaneous availability of `v1` and `v2` during the overlap period.

## Pre-release versions
=======

Append a pre-release suffix when shipping alpha or release-candidate builds:

```
0.2.0-alpha.1
0.2.0-rc.1
```

These follow semver pre-release semantics. CI will still tag and create a GitHub Release
for pre-release versions; consumers should pin exact versions for pre-releases.

## Changelog format

Follow [Keep a Changelog](https://keepachangelog.com/en/1.0.0/):

```markdown
## [x.y.z] - YYYY-MM-DD

### Added
- …

### Changed
- …

### Fixed
- …
```

The `[Unreleased]` section at the top of `CHANGELOG.md` accumulates changes that are
on `main` but not yet tagged. Move its contents to a versioned section when cutting a
release.
