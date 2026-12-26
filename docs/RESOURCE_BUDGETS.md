# Soroban Resource Budgets

Soroban fees depend on CPU instructions, memory, and ledger reads and writes.
This document defines how to measure them for the most expensive functions.

> **Status: not yet measured.** `contracts/payment-processing-contract/src/lib.rs`
> is truncated on `main` and the crate does not compile, so no figures can be
> recorded. Fill in the table once the contract builds. Do not use estimates.

## Functions to measure

Selected by expected cost from their design, not from measurements:

| Function | Expected cost driver | CPU instructions | Memory (bytes) | Read / write entries | % of CPU limit |
|---|---|---|---|---|---|
| `process_payment_with_signature` | Ed25519 verification, token transfer, index writes | pending | pending | pending | pending |
| `process_batch_payments` | One transfer and record per order; grows with batch size | pending | pending | pending | pending |
| `execute_refund` | Token transfer, payment and refund updates | pending | pending | pending | pending |
| `execute_multisig_payment` | Signature checks, token transfer | pending | pending | pending | pending |
| `get_merchant_payment_history` | Reads grow with page size | pending | pending | pending | pending |

## Measuring

Simulate against a testnet deployment of the exact WASM being released, with
realistic state and the largest batch and page sizes you intend to support:

```bash
CONTRACT_ID=C... SOURCE=my-key NETWORK=testnet \
  scripts/measure-budget.sh process_payment_with_signature --payer G... --order '{...}' ...
```

The script builds the transaction without submitting it, then prints the
simulated instructions, footprint, disk reads, writes and resource fee. Memory
is not part of the transaction resources; read it in a contract test with
`env.cost_estimate().budget().memory_bytes_cost()`. Record the commit, WASM SHA-256, network and date
with the results.

## Evaluating

Compare against the live network limits, which validators can change:

```bash
stellar network settings --network public
```

| Usage of any limit | Action |
|---|---|
| Below 60% | None |
| 60% to 80% | Open an optimisation issue |
| Above 80% | Do not deploy until reduced, or inputs are capped |
