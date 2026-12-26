# Glossary

Pulsar, Stellar and Soroban terms used in this repository. Keep entries in alphabetical order.

## Contract invocation

A call to a function on a deployed smart contract, submitted in a Stellar transaction. If it returns an error, all of its state changes are rolled back.

## Cursor pagination

Reading a long list one page at a time. Each response includes a cursor marking where the next page starts; an empty cursor means there are no more pages. See [ADR-0003](adr/0003-pagination-design.md).

## Ed25519

The public-key signature scheme used by Stellar accounts. Pulsar uses it to verify merchant-signed orders. See [ADR-0001](adr/0001-signature-scheme.md).

## Freighter

A browser extension wallet for Stellar. It holds the user's keys and signs transactions for web apps.

## Idempotency

The property that repeating a request has no additional effect. Retrying a payment is safe because an `order_id` can only be paid once.

## Idempotency key

A unique value identifying one logical operation. In Pulsar this is the `order_id`; reusing it returns `PaymentAlreadyExists`. See the [Idempotency Guide](IDEMPOTENCY_GUIDE.md).

## Ledger

A Stellar block: the network state after a set of transactions is applied. A new ledger closes roughly every 5 seconds.

## Ledger sequence

The number of a ledger, increasing by one each time a ledger closes. Storage lifetimes are measured in ledgers.

## Soroban

Stellar's smart contract platform. Contracts are written in Rust and compiled to WASM.

## Stroop

The smallest unit of a Stellar asset: 0.0000001 (10⁻⁷) of one unit. 1 XLM is 10,000,000 stroops.

## Token allowlist

An optional, admin-managed list of token contracts accepted for payment. Other tokens return `TokenNotAllowed` when it is enforced.

## TTL

Time to live: the number of ledgers a stored entry remains live. Persistent entries are archived when it runs out; temporary entries are deleted.

## TTL bump

Extending an entry's TTL so it stays live. Pulsar does this when entries are used.

## WASM

WebAssembly, the binary format that Soroban contracts are compiled to and deployed as.

## XDR

External Data Representation, the binary format Stellar uses for transactions and contract data. Merchants sign the XDR encoding of an order.
