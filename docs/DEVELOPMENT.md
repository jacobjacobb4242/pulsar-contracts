# Development Guide

This guide provides instructions for setting up a development environment and working with the Pulsar payment processing contract.

## Table of Contents

- [Quick Start](#quick-start)
- [System Architecture](#system-architecture)
- [Development Setup](#development-setup)
- [Apple Silicon (arm64)](#apple-silicon-arm64)
- [Building](#building)
- [Testing](#testing)
- [Local Network](#local-network)
- [Docker Compose Health Checks](#docker-compose-health-checks)
- [Docker Compose Network Topology](#docker-compose-network-topology)
- [Running Services Individually](#running-services-individually)
- [Environment Seeding](#environment-seeding)
- [Debugging](#debugging)
- [Common Tasks](#common-tasks)

## Quick Start

```bash
# 1. Clone the repository
git clone https://github.com/devEunicee/pulsar-contracts.git
cd pulsar-contracts

# 2. Install prerequisites
rustup target add wasm32-unknown-unknown

# 3. Build the contract
cd contracts/payment-processing-contract
cargo build --target wasm32-unknown-unknown --release

# 4. Run tests
cargo test

# 5. Start local network
stellar network container start local

# 6. Deploy contract
stellar contract deploy \
  --wasm target/wasm32-unknown-unknown/release/payment_processing_contract.wasm \
  --source-account admin \
  --network local

# 7. Seed test environment
export CONTRACT_ID="<returned_contract_id>"
bash scripts/seed.sh config/local.toml
```

## System Architecture

Pulsar is a distributed payment processing system. For a comprehensive overview of all services, their roles, and interactions, see [ARCHITECTURE.md](ARCHITECTURE.md).

**Key services**:

- **Smart Contract** (Soroban/WASM) — Payment logic, merchant management, refunds
- **REST API** (Node.js) — HTTP interface for order creation and payment submission
- **Event Indexer** (Node.js) — Streams contract events into PostgreSQL
- **Analytics Service** (optional) — Real-time payment analytics and reporting
- **Frontend** (React) — Merchant dashboard and payment UI

New contributors should read [ARCHITECTURE.md](ARCHITECTURE.md) to understand how these components interact.

## Development Setup

### Prerequisites

The following CLI tools are required to build, test, and deploy the contract:

| Tool | Minimum Version | Purpose | Install |
| --- | --- | --- | --- |
| `rustup` | 1.27.0 | Rust toolchain manager | https://www.rust-lang.org/tools/install |
| `cargo` / `rustc` | 1.79.0 (MSRV) | Build and test the contract | https://www.rust-lang.org/tools/install |
| `node` | 18.0.0 | Run helper scripts (e.g. load tests) | https://nodejs.org/ |
| `npm` | 9.0.0 | Install Node.js dependencies | https://nodejs.org/ |
| `stellar` (Stellar CLI) | 21.0.0 | Deploy and invoke contracts | https://developers.stellar.org/docs/tools/stellar-cli |

Optional:

- **Docker Desktop** — https://www.docker.com/products/docker-desktop (required only for the local Stellar network container)
- **Git** — https://git-scm.com/

> **Note:** `scripts/setup.sh` runs a `check_requirements` function before making any changes. If any required tool is missing or below its minimum version, the script prints the missing/outdated tools and exits non-zero without modifying the environment.

Verify your installations with:

```bash
rustc --version
cargo --version
node --version
npm --version
stellar --version
```

### Installation

```bash
# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Add WASM target
rustup target add wasm32-unknown-unknown

# Install Stellar CLI (macOS)
brew install stellar-cli

# Install Stellar CLI (Linux)
curl -L https://github.com/stellar/stellar-cli/releases/download/v21.0.0/stellar-cli-21.0.0-x86_64-unknown-linux-gnu.tar.gz | tar xz
sudo mv stellar /usr/local/bin/

# Verify installations
rustc --version
cargo --version
stellar --version
docker --version
```

## Apple Silicon (arm64)

M-series Macs build the contract natively. Rosetta 2, cross-compilation flags
and custom linker settings are not required, and there is no GPU-accelerated
build step.

```bash
xcode-select --install     # provides the linker; skip if already installed
bash scripts/setup.sh      # run from a native arm64 terminal

uname -m                   # arm64
rustc -vV | grep host      # host: aarch64-apple-darwin
```

### Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `linker 'cc' not found` or `xcrun: error: invalid active developer path` | Command Line Tools are missing. Run `xcode-select --install`. |
| `ld: symbol(s) not found for architecture arm64`, or `host: x86_64-apple-darwin` | Rust was installed from a Rosetta shell. Run `rustup set default-host aarch64-apple-darwin && rustup toolchain install stable && rustup default stable`, then `cargo clean`. |
| `can't find crate for 'core'` when building WASM | The active toolchain lacks the target. Run `rustup target add wasm32-unknown-unknown`. If it persists, check that `which cargo` is `~/.cargo/bin/cargo`, not a Homebrew Rust. |
| `uname -m` prints `x86_64` | The terminal is running under Rosetta. Disable **Open using Rosetta** in its Get Info window. |

### CI on macOS

`macos-latest` is an arm64 runner. The `macos-arm64` CI job is opt-in, to save
runner minutes:

```bash
gh workflow run ci.yml -f run_macos=true
```

## Building

### Build WASM

```bash
cd contracts/payment-processing-contract

# Debug build
cargo build --target wasm32-unknown-unknown

# Release build (optimized)
cargo build --target wasm32-unknown-unknown --release
```

### Build Output

- **Debug**: `target/wasm32-unknown-unknown/debug/payment_processing_contract.wasm`
- **Release**: `target/wasm32-unknown-unknown/release/payment_processing_contract.wasm`

## Testing

### Run All Tests

```bash
cd contracts/payment-processing-contract
cargo test
```

### Run Specific Test

```bash
cargo test test_register_merchant_success
```

### Run Tests with Output

```bash
cargo test -- --nocapture
```

### Run Tests in Parallel

```bash
cargo test -- --test-threads=4
```

### Generate Test Coverage

```bash
# Install tarpaulin
cargo install cargo-tarpaulin

# Generate coverage report
cargo tarpaulin --out Html --output-dir coverage
```

### Mutation Testing

Code coverage alone does not measure test quality — a test suite can have
high line coverage while still passing when logic is broken. Mutation testing
(`cargo-mutants`) deliberately introduces small faults ("mutants") into the
source code and checks whether the tests catch them.

#### Install cargo-mutants

```bash
cargo install cargo-mutants
```

#### Run Mutation Tests Locally

```bash
cd contracts/payment-processing-contract
cargo mutants
```

Useful options:

```bash
# Run only mutants in a specific file
cargo mutants --file src/payment.rs

# Limit to a subset of tests (faster iteration)
cargo mutants -- --test-threads=4

# List mutants without running them
cargo mutants --list

# Write results to a directory for inspection
cargo mutants --output mutants.out
```

#### Reading the Results

`cargo-mutants` prints a summary at the end of the run:

- **Mutation score** — the percentage of mutants that were *caught* (i.e. the
  test suite failed when the mutant was applied). A higher score means stronger
  tests; aim to keep it high and never let it regress.
- **Caught mutants** — the tests failed as expected, so the logic is covered.
- **Surviving mutants** — the tests still passed even though the code was
  mutated. These indicate gaps in the test suite and should be addressed by
  adding or strengthening tests.
- **Unviable mutants** — the mutant failed to compile; these are ignored in the
  score.
- **Timeout mutants** — the mutant caused the tests to hang; these count as
  caught.

Each surviving mutant is reported with its file, line, and the exact mutation
applied (e.g. `replace < with <=`), making it easy to locate the untested
branch.

#### Weekly CI Job

Mutation testing is too slow to run on every push, so it runs in a **weekly
scheduled CI job** (see `.github/workflows/mutation-testing.yml`). The job:

- Installs `cargo-mutants` as part of the CI toolchain
- Runs `cargo mutants` against `contracts/payment-processing-contract`
- Publishes the mutation score and the list of surviving mutants as a workflow
  artifact (`mutants-report`) and in the job summary

You can also trigger it manually from the GitHub Actions tab (**Run workflow**)
or via the CLI:

```bash
gh workflow run mutation-testing.yml
```

### Load Testing (Concurrent Payments)

The contract must behave correctly under concurrent payment submissions. A load
test submits many payments in parallel and verifies that the global payment
index and `GlobalStats.total_payments` stay consistent.

#### Prerequisites

- A deployed contract on **testnet** (see [Common Tasks](#deploy-contract))
- A funded admin account secret on testnet
- Node.js 18+ (for the `@stellar/stellar-sdk` script) or the Stellar CLI

#### Required Environment Variables

| Variable        | Description                                              |
| --------------- | -------------------------------------------------------- |
| `CONTRACT_ID`   | Deployed contract ID (`C...`)                            |
| `ADMIN_SECRET`  | Secret key (`S...`) of the funded admin/payer account    |
| `NETWORK`       | Network to target, e.g. `testnet`                        |
| `CONCURRENCY`   | Number of concurrent payments to submit (default `100`)  |

#### Run the Load Test

```bash
export CONTRACT_ID="<testnet_contract_id>"
export ADMIN_SECRET="<funded_testnet_secret>"
export NETWORK="testnet"
export CONCURRENCY=100

# Shell wrapper (invokes the Node script)
bash scripts/load-test.sh

# Or run the Node script directly
node scripts/load-test.js
```

#### Interpreting Results

- **Every transaction must either succeed or fail with an expected contract
  error** (e.g. duplicate order ID, expired order, insufficient balance). A
  panic, trap, or unexpected host error indicates a bug and the test fails.
- The script prints a summary of successes, expected failures, and unexpected
  failures. Any unexpected failure is reported with the transaction hash and
  error for triage.

#### Verifying `GlobalStats.total_payments`

After the run, query the global stats and confirm `total_payments` equals the
number of successful payments reported by the load test:

```bash
stellar contract invoke --id $CONTRACT_ID --source-account admin --network testnet \
  -- get_global_payment_stats --admins '["<ADMIN_ADDRESS>"]' --date_start null --date_end null
```

The `total_payments` field must match the success count from the load test
summary. A mismatch means the global index or stats increment is not
concurrency-safe.

#### Manual CI Step

The load test is **not** run on every push (it targets testnet and consumes
funds). It is exposed as a manual `workflow_dispatch` CI job. Trigger it from
the GitHub Actions tab (**Run workflow**) or via the CLI:

```bash
gh workflow run load-test.yml -f concurrency=100
```

## Local Network

### Start Local Network

```bash
stellar network container start local
```

### Stop Local Network

```bash
stellar network container stop local
```

### Restart Local Network

```bash
stellar network container restart local
```

### View Local Network Logs

```bash
stellar network container logs local
```

## Docker Compose Health Checks

The `docker-compose.yml` stack uses health checks to prevent services from starting before their dependencies are ready.

### PostgreSQL Health Check

The `postgres` service defines a `healthcheck` that runs `pg_isready` inside the container:

```yaml
services:
  postgres:
    image: postgres:16-alpine
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U ${POSTGRES_USER:-pulsar} -d ${POSTGRES_DB:-pulsar}"]
      interval: 5s
      timeout: 5s
      retries: 10
      start_period: 10s
```

Postgres is only marked `healthy` once `pg_isready` succeeds, so dependent services never connect to a database that is still initializing.

### Service Dependencies

The `indexer` and `api` services wait for PostgreSQL to become healthy before starting:

```yaml
services:
  indexer:
    depends_on:
      postgres:
        condition: service_healthy

  api:
    depends_on:
      postgres:
        condition: service_healthy
```

If the database fails to become healthy within the configured retries, `docker compose up` reports the failure instead of leaving services in a crash loop that requires manual restarts.

### Health Endpoints

The `indexer` and `webhook` services expose an HTTP `/health` endpoint that returns `200 OK` when the service is ready:

```bash
# Indexer health
curl -f http://localhost:3001/health

# Webhook service health
curl -f http://localhost:3002/health
```

These endpoints are also used by the containers' own `healthcheck` blocks, so `docker compose ps` reflects their readiness.

### Inspecting Health Status

```bash
# Show container status, including health
docker compose ps

# Inspect the raw health state of a specific service
docker inspect --format '{{json .State.Health}}' $(docker compose ps -q postgres)

# Follow health check logs
docker compose logs -f postgres indexer webhook
```

A healthy stack shows `(healthy)` next to each service in `docker compose ps`. Services still starting show `(health: starting)`, and failing checks show `(unhealthy)`.

## Running Services Individually

When you are only working on one part of the system, you do not need to bring up the
entire Docker Compose stack. Each service can be started on its own against a local
PostgreSQL instance (or the local Stellar network for the indexer).

> **Tip:** Start PostgreSQL first if the service needs a database:
>
> ```bash
> docker compose up -d postgres
> ```

### Indexer

The indexer watches the Stellar network for contract events and writes them to
PostgreSQL.

```bash
# From the repository root
cd services/indexer
cp .env.example .env   # then edit values as needed
cargo run
```

| Variable          | Required | Example                                  | Description                                   |
| ----------------- | -------- | ---------------------------------------- | --------------------------------------------- |
| `DATABASE_URL`    | Yes      | `postgres://pulsar:pulsar@localhost:5432/pulsar` | PostgreSQL connection string          |
| `RPC_URL`         | Yes      | `http://localhost:8000/soroban/rpc`      | Soroban RPC endpoint (local or testnet)       |
| `CONTRACT_ID`     | Yes      | `CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4` | Contract to index |
| `START_LEDGER`    | No       | `0`                                      | Ledger to start indexing from                 |
| `POLL_INTERVAL_MS`| No       | `5000`                                   | Polling interval in milliseconds              |
| `PORT`            | No       | `3001`                                   | Health endpoint port                          |

Example `.env`:

```dotenv
DATABASE_URL=postgres://pulsar:pulsar@localhost:5432/pulsar
RPC_URL=http://localhost:8000/soroban/rpc
CONTRACT_ID=CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4
START_LEDGER=0
POLL_INTERVAL_MS=5000
PORT=3001
```

Verify it is running:

```bash
curl -f http://localhost:3001/health
```

### Analytics Service

The analytics service aggregates indexed payment data and serves reporting queries.

```bash
cd services/analytics
cp .env.example .env
cargo run
```

| Variable       | Required | Example                                          | Description                          |
| -------------- | -------- | ------------------------------------------------ | ------------------------------------ |
| `DATABASE_URL` | Yes      | `postgres://pulsar:pulsar@localhost:5432/pulsar` | PostgreSQL connection string         |
| `PORT`         | No       | `3003`                                           | HTTP port for the analytics service  |
| `LOG_LEVEL`    | No       | `info`                                           | Log verbosity (`debug`, `info`, `warn`) |

Example `.env`:

```dotenv
DATABASE_URL=postgres://pulsar:pulsar@localhost:5432/pulsar
PORT=3003
LOG_LEVEL=info
```

### Webhook Service

The webhook service delivers payment events to registered merchant webhook URLs.

```bash
cd services/webhook
cp .env.example .env
cargo run
```

| Variable          | Required | Example                                          | Description                              |
| ----------------- | -------- | ------------------------------------------------ | ---------------------------------------- |
| `DATABASE_URL`    | Yes      | `postgres://pulsar:pulsar@localhost:5432/pulsar` | PostgreSQL connection string             |
| `RPC_URL`         | Yes      | `http://localhost:8000/soroban/rpc`              | Soroban RPC endpoint                     |
| `CONTRACT_ID`     | Yes      | `CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4` | Contract to listen to           |
| `PORT`            | No       | `3002`                                           | Health endpoint port                     |
| `RETRY_ATTEMPTS`  | No       | `3`                                              | Delivery retry attempts per webhook      |

Example `.env`:

```dotenv
DATABASE_URL=postgres://pulsar:pulsar@localhost:5432/pulsar
RPC_URL=http://localhost:8000/soroban/rpc
CONTRACT_ID=CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4
PORT=3002
RETRY_ATTEMPTS=3
```

Verify it is running:

```bash
curl -f http://localhost:3002/health
```

### REST API

The REST API exposes read endpoints over the indexed data.

```bash
cd services/api
cp .env.example .env
cargo run
```

| Variable       | Required | Example                                          | Description                     |
| -------------- | -------- | ------------------------------------------------ | ------------------------------- |
| `DATABASE_URL` | Yes      | `postgres://pulsar:pulsar@localhost:5432/pulsar` | PostgreSQL connection string    |
| `PORT`         | No       | `3000`                                           | HTTP port for the API           |
| `CORS_ORIGIN`  | No       | `*`                                              | Allowed CORS origin             |

Example `.env`:

```dotenv
DATABASE_URL=postgres://pulsar:pulsar@localhost:5432/pulsar
PORT=3000
CORS_ORIGIN=*
```

### Contract Tests

Contract tests run entirely in-process and do not require PostgreSQL, Docker, or a
running network.

```bash
cd contracts/payment-processing-contract

# Run the full contract test suite
cargo test

# Run a single test
cargo test test_register_merchant_success

# Run with output
cargo test -- --nocapture
```

| Variable         | Required | Example | Description                                              |
| ---------------- | -------- | ------- | -------------------------------------------------------- |
| `RUST_BACKTRACE` | No       | `1`     | Show backtraces on test failure                          |
| `RUST_LOG`       | No       | `debug` | Enable verbose logging from the Soroban SDK test harness |

Example `.env` (optional, for debugging):

```dotenv
RUST_BACKTRACE=1
RUST_LOG=debug
```

### Troubleshooting FAQ

**`error: failed to connect to database: Connection refused` / `database not running`**

The service cannot reach PostgreSQL. Confirm the container is up and healthy:

```bash
docker compose up -d postgres
docker compose ps postgres        # should show (healthy)
```

Then verify `DATABASE_URL` in your `.env` points at `localhost:5432` (not the
Docker service name `postgres`, which only resolves inside the Compose network).

**`missing RPC_URL` / `invalid RPC endpoint` / `failed to fetch ledger`**

The indexer and webhook service require a reachable Soroban RPC endpoint. For a
local network, start it and confirm the URL:

```bash
stellar network container start local
curl -f http://localhost:8000/soroban/rpc
```

For testnet, use `RPC_URL=https://soroban-testnet.stellar.org`.

**`CONTRACT_ID is not set` / `invalid contract ID`**

Set `CONTRACT_ID` to a valid contract ID starting with `C` (56 characters). Deploy
the contract first (see [Deploy Contract](#deploy-contract)) or copy the ID from
`config/local.toml`.

**`Address already in use`**

Another process (often a previously started service or a Compose container) is
bound to the port. Find and stop it, or change `PORT` in your `.env`:

```bash
lsof -i :3001
docker compose down
```

**`relation "payments" does not exist` / missing tables**

The database schema has not been applied. Run the migrations against your local
database:

```bash
docker compose up -d postgres
# apply migrations (see services/*/migrations or scripts/)
bash scripts/seed.sh config/local.toml
```

**Service starts but `/health` never returns `200 OK`**

Check the service logs for the underlying error (`RUST_LOG=debug cargo run`), and
confirm all required variables from the table above are present in `.env`.

## Docker Compose Network Topology

The `docker-compose.yml` stack does **not** rely on the default bridge network. Instead, it defines two explicit, isolated networks so that a compromised service cannot reach unrelated services on arbitrary ports:

| Network    | Purpose                                   | Attached services                          |
| ---------- | ----------------------------------------- | ------------------------------------------ |
| `data-net` | Data plane: database and data consumers  | `postgres`, `indexer`, `analytics`         |
| `web-net`  | Web plane: public-facing HTTP services    | `api`, `webhook`, `frontend`               |

```
                    ┌──────────────────────────────┐
                    │           data-net           │
                    │                              │
                    │  postgres ◄── indexer        │
                    │      ▲                       │
                    │      └──── analytics         │
                    └──────────────┬───────────────┘
                                   │
                                   │  api (only service on both)
                                   │
                    ┌──────────────┴───────────────┐
                    │            web-net           │
                    │                              │
                    │  api ◄── webhook             │
                    │   ▲                          │
                    │   └──── frontend             │
                    └──────────────────────────────┘
```

### Least-Privilege Rationale

Each service is attached only to the network(s) it actually needs:

- **`postgres`** — `data-net` only. It must never be reachable from the public web tier.
- **`indexer`** — `data-net` only. It reads/writes the database and has no reason to talk to `webhook` or `frontend`.
- **`analytics`** — `data-net` only. It queries the database and does not serve HTTP traffic.
- **`webhook`** — `web-net` only. It receives callbacks and must not be able to reach the database directly.
- **`frontend`** — `web-net` only. It talks to `api` and nothing else.
- **`api`** — attached to **both** `data-net` and `web-net`. This is intentional: `api` is the only service that bridges the web tier to the database, so it is the single controlled boundary between the two planes.

Because Docker only allows containers to communicate when they share at least one network, the `indexer` cannot reach the `webhook` service (and vice versa), and neither `webhook` nor `frontend` can connect directly to `postgres`.

### Verifying Network Isolation

Confirm the network assignments:

```bash
# List the networks defined by the stack
docker network ls | grep pulsar

# Show which networks each container is attached to
docker inspect --format '{{.Name}}: {{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{end}}' \
  $(docker compose ps -q)
```

Verify that cross-network connections are refused. From inside the `indexer` container, a request to the `webhook` service should fail to resolve/connect:

```bash
# Should fail: indexer (data-net) -> webhook (web-net)
docker compose exec indexer sh -c 'nc -zv webhook 3002' || echo "Blocked as expected"

# Should fail: webhook (web-net) -> postgres (data-net)
docker compose exec webhook sh -c 'nc -zv postgres 5432' || echo "Blocked as expected"

# Should succeed: api (both networks) -> postgres (data-net)
docker compose exec api sh -c 'nc -zv postgres 5432'
```

If any of the "should fail" commands succeed, a service has been attached to a network it does not need — review its `networks:` block in `docker-compose.yml`.

## Environment Seeding

### Seed Local Environment

```bash
# Set contract ID
export CONTRACT_ID="CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4"

# Run seeding script
bash scripts/seed.sh config/local.toml
```

### Seed Testnet Environment

```bash
export CONTRACT_ID="<testnet_contract_id>"
bash scripts/seed.sh config/testnet.toml
```

### Custom Seeding

Edit `config/local.toml` to customize:
- Number of merchants
- Number of payments
- Number of refunds
- Merchant categories
- Payment amounts

See [SEEDING_GUIDE.md](SEEDING_GUIDE.md) for detailed instructions.

## Debugging

### Enable Debug Logging

```bash
# Set Rust backtrace
export RUST_BACKTRACE=1

# Run tests with backtrace
cargo test -- --nocapture
```

### Inspect Contract State

```bash
# Query merchant
stellar contract invoke --id $CONTRACT_ID --source-account admin --network local \
  -- get_merchant --merchant_address <ADDRESS>

# Query payment
stellar contract invoke --id $CONTRACT_ID --source-account admin --network local \
  -- get_payment_by_id --caller <ADDRESS> --order_id "ORDER_001"

# Query global stats
stellar contract invoke --id $CONTRACT_ID --source-account admin --network local \
  -- get_global_payment_stats --admins '["<ADMIN_ADDRESS>"]' --date_start null --date_end null
```

### Check Contract Version

```bash
stellar contract invoke --id $CONTRACT_ID --source-account admin --network local \
  -- get_version
```

## Common Tasks

### Deploy Contract

```bash
# Build
cargo build --target wasm32-unknown-unknown --release

# Deploy to local network
stellar contract deploy \
  --wasm target/wasm32-unknown-unknown/release/payment_processing_contract.wasm \
  --source-account admin \
  --network local
```

### Initialize Admin

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source-account admin \
  --network local \
  -- set_admin \
  --admin <ADMIN_ADDRESS>
```

### Register Merchant

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source-account merchant \
  --network local \
  -- register_merchant \
  --merchant_address <MERCHANT_ADDRESS> \
  --name "My Store" \
  --description "Store description" \
  --contact_info "contact@store.com" \
  --category Retail \
  --signing_public_key null
```

### Process Payment

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source-account payer \
  --network local \
  -- process_payment_with_signature \
  --payer <PAYER_ADDRESS> \
  --order '{"order_id":"ORDER_001","merchant_address":"<MERCHANT>","payer":"<PAYER>","token":"<TOKEN>","amount":1000,"description":"Test","expires_at":0}' \
  --signature <64_BYTE_HEX> \
  --merchant_public_key <32_BYTE_HEX>
```

### Query Merchant Stats

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source-account merchant \
  --network local \
  -- get_merchant_stats \
  --merchant <MERCHANT_ADDRESS> \
  --date_start null \
  --date_end null
```

## Code Standards

- **Formatting**: `cargo fmt`
- **Linting**: `cargo clippy -- -D warnings`
- **License headers**: All `.rs` files must start with `// SPDX-License-Identifier: MIT`
- **Tests**: Every new function must have at least one unit test
- **No unsafe**: Do not use `unsafe` blocks
- **No std**: Keep `#![no_std]` for contract crate

## Useful Resources

- [Soroban Documentation](https://developers.stellar.org/docs/learn/soroban)
- [Stellar CLI Reference](https://developers.stellar.org/docs/tools/stellar-cli)
- [Rust Book](https://doc.rust-lang.org/book/)
- [Soroban SDK](https://docs.rs/soroban-sdk/)

## Getting Help

- Check [CONTRIBUTING.md](../CONTRIBUTING.md) for contribution guidelines
- Review [README.md](../README.md) for API documentation
- See [SEEDING_GUIDE.md](SEEDING_GUIDE.md) for environment setup
- Open an issue on GitHub for bugs or feature requests
