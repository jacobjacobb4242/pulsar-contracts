# Pulsar Contract API Reference

This document is the authoritative reference for off-chain integrators building
React frontends, Node.js backends, or any other client that interacts with the
Pulsar Soroban smart contract.

A machine-readable ABI is available at [`docs/contract-abi.json`](./contract-abi.json).

---

## Table of Contents

- [Data Types](#data-types)
- [Functions](#functions)
  - [Admin](#admin)
  - [Merchant Management](#merchant-management)
  - [Payment Processing](#payment-processing)
  - [Batch Payment Initiation](#batch-payment-initiation)
  - [Payment Queries](#payment-queries)
  - [Refunds](#refunds)
  - [Multi-Signature Payments](#multi-signature-payments)
  - [Admin Config](#admin-config)
- [Events](#events)
- [Error Codes](#error-codes)
- [HTTP Error Response Format](#http-error-response-format)
- [TypeScript SDK](#typescript-sdk)
- [HTTP API (Off-Chain Services)](#http-api-off-chain-services)
  - [API Versioning](#api-versioning)
  - [Health Endpoints](#health-endpoints)
  - [Merchant Routes](#merchant-routes)
  - [Payment Routes](#payment-routes)
  - [Analytics Service](#analytics-service)
  - [Webhook Registration](#webhook-registration)
  - [DLQ Admin](#dlq-admin)

---

## Data Types

### Primitive mappings

| Soroban type   | TypeScript type | Notes |
|---|---|---|
| `Address`      | `string`        | Stellar G… or C… address |
| `Bytes`        | `Buffer` / `Uint8Array` / hex string | Raw byte array |
| `BytesN<32>`   | `Uint8Array` (32 bytes) | Fixed-length byte array |
| `BytesN<64>`   | `Uint8Array` (64 bytes) | ed25519 signature |
| `String`       | `string`        | UTF-8 string |
| `u32`          | `number`        | 32-bit unsigned integer |
| `u64`          | `bigint`        | 64-bit unsigned integer |
| `i128`         | `bigint`        | 128-bit signed integer (token amounts) |
| `bool`         | `boolean`       | |
| `Option<T>`    | `T \| null`     | Use `null` to represent `None` |
| `Vec<T>`       | `T[]`           | Array |

---

### `MerchantCategory` (enum)

```
Retail | Food | Services | Digital | Other
```

---

### `PaymentStatus` (enum)

```
Completed | PartiallyRefunded | FullyRefunded
```

---

### `RefundStatus` (enum)

```
Pending | Approved | Rejected | Completed | Disputed
```

---

### `SortField` (enum)

```
Date | Amount
```

---

### `SortOrder` (enum)

```
Ascending | Descending
```

---

### `StatusFilter` (enum)

```
Any | Completed | PartiallyRefunded | FullyRefunded
```

---

### `Merchant` (struct)

| Field                | Type                    | Description |
|---|---|---|
| `address`            | `Address`               | Merchant Stellar address |
| `name`               | `String`                | Display name. **Max 100 bytes** (`MAX_MERCHANT_NAME_LEN`) |
| `description`        | `String`                | Merchant description. **Max 500 bytes** (`MAX_MERCHANT_DESCRIPTION_LEN`) |
| `contact_info`       | `String`                | Contact email/URL. **Max 200 bytes** (`MAX_MERCHANT_CONTACT_LEN`) |
| `category`           | `MerchantCategory`      | Business category |
| `active`             | `bool`                  | Whether the merchant is active |
| `registered_at`      | `u64`                   | Unix timestamp of registration |
| `signing_public_key` | `Option<BytesN<32>>`    | ed25519 public key for order signing (`None` = no key stored) |

---

### `PaymentOrder` (struct)

Used as input to `process_payment_with_signature` and `initiate_multisig_payment`.

| Field              | Type      | Description |
|---|---|---|
| `order_id`         | `Bytes`   | Unique order identifier — used as the idempotency key |
| `merchant_address` | `Address` | Destination merchant |
| `payer`            | `Address` | Source payer |
| `token`            | `Address` | Token contract address |
| `amount`           | `i128`    | Payment amount in the token's smallest unit |
| `description`      | `String`  | Human-readable description |
| `expires_at`       | `u64`     | Unix timestamp (seconds). `0` = never expires |
| `metadata`         | `Bytes`   | Optional opaque metadata. **Max 1024 bytes** (`MAX_METADATA_SIZE_BYTES`) |

---

### `PaymentRecord` (struct)

Returned by `get_payment_by_id` and inside `PaymentPage`.

| Field                  | Type            | Description |
|---|---|---|
| `order_id`             | `Bytes`         | |
| `merchant_address`     | `Address`       | |
| `payer`                | `Address`       | |
| `token`                | `Address`       | |
| `amount`               | `i128`          | Original payment amount |
| `refunded_amount`      | `i128`          | Total refunded so far |
| `pending_refund_amount`| `i128`          | Amount in pending/approved refunds |
| `status`               | `PaymentStatus` | Current status |
| `paid_at`              | `u64`           | Unix timestamp of payment |
| `description`          | `String`        | |

---

### `PaymentReceipt` (struct)

Returned by `get_payment_receipt`.

| Field              | Type            | Description |
|---|---|---|
| `order_id`         | `Bytes`         | |
| `amount`           | `i128`          | Original payment amount |
| `token`            | `Address`       | |
| `merchant_address` | `Address`       | |
| `merchant_name`    | `String`        | Registered display name |
| `payer`            | `Address`       | |
| `status`           | `PaymentStatus` | Status at time of query |
| `paid_at`          | `u64`           | Unix timestamp of payment |

---

### `RefundRecord` (struct)

| Field           | Type           | Description |
|---|---|---|
| `refund_id`     | `Bytes`        | |
| `order_id`      | `Bytes`        | Associated payment |
| `amount`        | `i128`         | Refund amount |
| `reason`        | `String`       | |
| `status`        | `RefundStatus` | |
| `initiated_by`  | `Address`      | Payer or merchant who initiated |
| `initiated_at`  | `u64`          | Unix timestamp |
| `dispute_reason`| `String`       | Empty string if not disputed |

---

### `MultisigPayment` (struct)

| Field              | Type             | Description |
|---|---|---|
| `payment_id`       | `Bytes`          | |
| `order`            | `PaymentOrder`   | |
| `required_signers` | `Vec<Address>`   | All must sign before execution |
| `signatures`       | `Vec<Address>`   | Signers who have signed so far |
| `executed`         | `bool`           | |
| `expires_at`       | `u64`            | |
| `created_at`       | `u64`            | |

---

### `PaymentFilter` (struct)

All fields are optional. Omit or pass `null` to match all values.

| Field        | Type                    | Description |
|---|---|---|
| `date_start` | `Option<u64>`           | Payments on or after this Unix timestamp |
| `date_end`   | `Option<u64>`           | Payments on or before this Unix timestamp |
| `amount_min` | `Option<i128>`          | Minimum payment amount (inclusive) |
| `amount_max` | `Option<i128>`          | Maximum payment amount (inclusive) |
| `tokens`     | `Option<Vec<Address>>`  | Filter by token(s). `null` or empty = all tokens |
| `status`     | `StatusFilter`          | Payment status filter (default: `Any`) |

---

### `PaymentPage` (struct)

| Field         | Type                    | Description |
|---|---|---|
| `records`     | `Vec<PaymentRecord>`    | Current page of results |
| `next_cursor` | `Option<Bytes>`         | Opaque cursor — encode as base64 for textual transport. `null` = last page |
| `total`       | `u32`                   | Total matching records (before pagination) |

---

### `RefundPage` (struct)

| Field         | Type                    | Description |
|---|---|---|
| `records`     | `Vec<RefundRecord>`     | Current page of results |
| `next_cursor` | `Option<Bytes>`         | Opaque cursor — encode as base64 for textual transport. `null` = last page |
| `total`       | `u32`                   | Total refunds (before pagination) |

---

### `GlobalStats` (struct)

| Field                 | Type   | Description |
|---|---|---|
| `total_payments`      | `u64`  | Total payments processed |
| `total_volume`        | `i128` | Total payment volume |
| `total_refunds`       | `u64`  | Total refunds |
| `total_refund_volume` | `i128` | Total refund volume |

---

### `MerchantStats` (struct)

| Field                 | Type      | Description |
|---|---|---|
| `merchant_address`    | `Address` | |
| `total_payments`      | `u64`     | |
| `total_volume`        | `i128`    | |
| `total_refunds`       | `u64`     | |
| `total_refund_volume` | `i128`    | |

---

## Functions

### Admin

#### `set_admin(admin: Address)`

One-time initialisation. The caller becomes admin and the contract version is
set to `1`. Fails with `AdminAlreadySet` if called again.

#### `get_version() → u32`

Returns the current contract version.

#### `ping() → u64`

Health-check. Returns the current ledger timestamp.

#### `upgrade(admin: Address, new_wasm_hash: BytesN<32>)`

Upgrades the contract WASM in-place. Admin only. See README for the full
upgrade procedure.

---

### Merchant Management

#### `register_merchant(merchant_address, name, description, contact_info, category)`

Registers a new merchant. The caller must be `merchant_address`.

**Parameters**

| Name               | Type               |
|---|---|
| `merchant_address` | `Address`          |
| `name`             | `String`           |
| `description`      | `String`           |
| `contact_info`     | `String`           |
| `category`         | `MerchantCategory` |

**Field length limits**: `name` is capped at **100 bytes**
(`MAX_MERCHANT_NAME_LEN`), `description` at **500 bytes**
(`MAX_MERCHANT_DESCRIPTION_LEN`), and `contact_info` at **200 bytes**
(`MAX_MERCHANT_CONTACT_LEN`). Exceeding any limit fails with `InvalidInput`.

**Errors**: `MerchantAlreadyRegistered`, `InvalidInput` (field exceeds length limit)

---

#### `deactivate_merchant(caller: Address, merchant_address: Address)`

Deactivates a merchant. Callable by the merchant themselves or the admin.

**Errors**: `Unauthorized`, `MerchantNotFound`

---

#### `self_deactivate_merchant(merchant_address: Address)`

Merchant self-service deactivation. The caller must authenticate as
`merchant_address` and can only deactivate their own account — attempting to
deactivate any other merchant fails with `Unauthorized`.

Deactivating the account also **cancels all active subscriptions** for the
merchant. Emits the `merchant_deactivated` event with `merchant_address` and
`caller` both set to the merchant's address.

**Parameters**

| Name               | Type      |
|---|---|
| `merchant_address` | `Address` |

**Errors**: `Unauthorized` (caller is not `merchant_address`), `MerchantNotFound`,
`MerchantInactive` (merchant is already deactivated)

---

#### `get_merchant(merchant_address: Address) → Merchant`

Returns the `Merchant` struct.

**Errors**: `MerchantNotFound`

---

### Payment Processing

#### `process_payment_with_signature(payer, order, signature, merchant_public_key)`

Transfers `order.amount` tokens from `payer` to `order.merchant_address` after
verifying that `signature` is a valid ed25519 signature of the serialised
`order` using `merchant_public_key`.

| Parameter            | Type           |
|---|---|
| `payer`              | `Address`      |
| `order`              | `PaymentOrder` |
| `signature`          | `BytesN<64>`   |
| `merchant_public_key`| `BytesN<32>`   |

**Errors**: `MerchantNotFound`, `MerchantInactive`, `PaymentAlreadyExists` (idempotent), `InvalidAmount`, `InvalidSignature`, `PaymentExpired`, `InvalidInput` (metadata too large)

> **Idempotency**: `PaymentAlreadyExists` means the same `order_id` was already
> processed. Off-chain clients should treat this as a success on retry. See
> [IDEMPOTENCY_GUIDE.md](./IDEMPOTENCY_GUIDE.md).

> **Metadata size limit**: `order.metadata` is capped at **1024 bytes**
> (`helper::MAX_METADATA_SIZE_BYTES`). The limit is validated by the standalone
> `validate_metadata_size` helper, which is invoked on **every** code path that
> writes metadata to storage (including any future metadata update operations),
> so oversized metadata can never be persisted. Exceeding the limit fails with
> `InvalidInput`.

---

### HTTP API: `POST /api/v1/payments`

The backend exposes `POST /api/v1/payments` as a thin wrapper around
`process_payment_with_signature`.

#### `Idempotency-Key` header

Clients **should** send an `Idempotency-Key` request header with every call:

- Use a **stable, unique key per logical payment** (e.g. a UUID generated once
  and reused for all retries of that payment). Do not generate a new key on
  retry, or the retry will be treated as a new submission.
- The server caches the response for a given key for **24 hours**.
- On replay (same key within the cache window), the server returns the
  **cached response** instead of submitting a new payment. The replayed
  response includes `idempotent: true` so clients can distinguish it from a
  fresh submission.
- After 24 hours the cache entry expires and the key may be reused.

```http
POST /api/v1/payments
Content-Type: application/json
Idempotency-Key: 6f1c2b9e-3a4d-4f8e-9c1a-2b7d5e0f8a31

{ "payer": "G...", "order": { ... }, "signature": "...", "merchantPublicKey": "..." }
```

```json
{ "success": true, "idempotent": true, "payment": { ... } }
```

See [IDEMPOTENCY_GUIDE.md](./IDEMPOTENCY_GUIDE.md) for end-to-end retry guidance.

---

### Batch Payment Initiation

#### `POST /api/v1/payments/batch`

Submits multiple payment orders in a single HTTP request. Each order is
submitted as its own Soroban transaction (one `process_payment_with_signature`
invocation per order), so a failure in one order does not roll back the others.
All results are returned together in a single response.

**Batch size limit**: a maximum of **50** orders per request. Requests with more
than 50 orders are rejected with HTTP `400` and error code `InvalidInput`; no
orders are submitted.

**Request body**

| Field    | Type             | Description |
|---|---|---|
| `orders` | `BatchPaymentItem[]` | 1–50 payment orders to submit |

Each `BatchPaymentItem`:

| Field                 | Type           | Description |
|---|---|---|
| `payer`               | `Address`      | Source payer |
| `order`               | `PaymentOrder` | Order to process (see [`PaymentOrder`](#paymentorder-struct)) |
| `signature`           | `BytesN<64>`   | ed25519 signature over the serialised `order` |
| `merchant_public_key` | `BytesN<32>`   | Merchant public key used to verify `signature` |

```json
{
  "orders": [
    {
      "payer": "G...",
      "order": {
        "order_id": "ORDER-001",
        "merchant_address": "G...",
        "payer": "G...",
        "token": "C...",
        "amount": "1000",
        "description": "Coffee purchase",
        "expires_at": 0
      },
      "signature": "…64 bytes…",
      "merchant_public_key": "…32 bytes…"
    }
  ]
}
```

**Response body**

| Field     | Type                 | Description |
|---|---|---|
| `results` | `BatchPaymentResult[]` | One entry per submitted order, in request order |
| `succeeded` | `u32`              | Number of orders that succeeded |
| `failed`  | `u32`                | Number of orders that failed |

Each `BatchPaymentResult`:

| Field      | Type             | Description |
|---|---|---|
| `index`    | `u32`            | Position of the order in the request (0-based) |
| `order_id` | `Bytes`          | `order_id` from the submitted order |
| `success`  | `bool`           | `true` if the payment was processed |
| `tx_hash`  | `Option<String>` | Soroban transaction hash on success, `null` on failure |
| `error`    | `Option<String>` | Error name (see [Error Codes](#error-codes)) on failure, `null` on success |

> **Idempotency**: an order that fails with `PaymentAlreadyExists` is reported
> as a failure in `results` with `error: "PaymentAlreadyExists"`. Clients should
> treat that specific error as a success on retry, exactly as with the single
> payment endpoint.

**Example — all orders succeed** (`200 OK`)

```json
{
  "results": [
    { "index": 0, "order_id": "ORDER-001", "success": true, "tx_hash": "abc…", "error": null },
    { "index": 1, "order_id": "ORDER-002", "success": true, "tx_hash": "def…", "error": null }
  ],
  "succeeded": 2,
  "failed": 0
}
```

**Example — mixed success/failure** (`200 OK`)

```json
{
  "results": [
    { "index": 0, "order_id": "ORDER-001", "success": true,  "tx_hash": "abc…", "error": null },
    { "index": 1, "order_id": "ORDER-002", "success": false, "tx_hash": null,   "error": "MerchantInactive" },
    { "index": 2, "order_id": "ORDER-003", "success": false, "tx_hash": null,   "error": "InvalidSignature" }
  ],
  "succeeded": 1,
  "failed": 2
}
```

**Example — over the batch limit** (`400 Bad Request`)

```json
{
  "error": "InvalidInput",
  "message": "Batch size exceeds maximum of 50 orders"
}
```

---

### Payment Queries

#### `get_payment_by_id(caller: Address, order_id: Bytes) → PaymentRecord`

Accessible by the payer, merchant, or admin.

**Errors**: `Unauthorized`, `PaymentNotFound`

---

#### `get_payment_receipt(caller: Address, order_id: Bytes) → PaymentReceipt`

Returns the on-chain data for a payment receipt (see
[RECEIPT_FORMAT.md](RECEIPT_FORMAT.md)). `caller` must authenticate and be the
payer, the merchant, or an admin.

**Errors**: `Unauthorized`, `PaymentNotFound`, `MerchantNotFound`

---

#### `get_merchant_payment_history(merchant, cursor, limit, filter, sort_field, sort_order) → PaymentPage`

Returns a paginated page of payments for a merchant.

| Parameter    | Type                  | Notes |
|---|---|---|
| `merchant`   | `Address`             | |
| `cursor`     | `Option<Bytes>`       | `null` for first page |
| `limit`      | `u32`                 | Max 100 |
| `filter`     | `Option<PaymentFilter>`| `null` for no filter |
| `sort_field` | `SortField`           | |
| `sort_order` | `SortOrder`           | |

---

#### `get_payer_payment_history(payer, cursor, limit, filter, sort_field, sort_order) → PaymentPage`

Same signature as `get_merchant_payment_history` but scoped to a payer.

---

#### REST: `GET /api/v1/payments`

Returns a paginated page of payments. Accepts the following query parameters:

| Parameter | Type     | Notes |
|---|---|---|
| `cursor`  | `string` | Opaque cursor from a previous response. Omit for the first page |
| `limit`   | `number` | Page size. **Maximum 100** (configurable via the `MAX_PAGE_SIZE` env var) |

**Maximum page size**: `limit` is capped at **100** by default. The cap can be
raised or lowered by setting the `MAX_PAGE_SIZE` environment variable on the
server.

**Errors**: If the requested `limit` exceeds the cap, the endpoint responds with
**HTTP 422 Unprocessable Entity** and a descriptive error body, e.g.:

```json
{
  "error": "limit exceeds maximum page size",
  "max_page_size": 100
}
```

Clients should clamp their requested `limit` to the documented maximum (or read
it from the error response) and retry.

---

#### `get_global_payment_stats(admin, date_start, date_end) → GlobalStats`

Admin only. Returns aggregate stats across all merchants.

> **Known limitation**: `date_start` / `date_end` are currently a no-op (SC-003).

---

#### `get_merchant_stats(caller, merchant, date_start, date_end) → MerchantStats`

Returns revenue and refund statistics for a merchant.

| Parameter    | Type      | Notes |
|---|---|---|
| `caller`     | `Address` | Authenticated caller — must be the admin or `merchant` |
| `merchant`   | `Address` | Merchant whose stats are being queried |
| `date_start` | `Option<u64>` | `null` for no lower bound |
| `date_end`   | `Option<u64>` | `null` for no upper bound |

**Access control**: `caller` must be authenticated and must be either the
admin or the merchant whose stats are being queried. Any other address is
rejected with `Unauthorized`, so integrators must pass the correct caller
address (and sign the invocation as that address).

- No date range: returns cached stats — O(1).
- With date range: computes on-demand — O(n) where n = merchant's payment count.

**Errors**: `Unauthorized`, `MerchantNotFound`

---

### Refunds

Refund window: **30 days + 1-hour grace buffer** from `paid_at`. Both values are
configurable by the admin via `set_refund_window` (see [Admin Config](#admin-config));
the values above are the defaults applied on first access.

#### `initiate_refund(caller, refund_id, order_id, amount, reason)`

**Errors**: `RefundAlreadyExists` (idempotent), `RefundWindowExpired`, `RefundAmountExceedsPayment`

#### `approve_refund(caller: Address, refund_id: Bytes)`

Callable by merchant or admin.

#### `reject_refund(caller: Address, refund_id: Bytes)`

Callable by merchant or admin.

#### `execute_refund(refund_id: Bytes)`

Transfers funds. Requires merchant auth. Refund must be in `Approved` state.

#### `get_refund_status(refund_id: Bytes) → RefundStatus`

---

#### `get_refund(caller: Address, refund_id: Bytes) → RefundRecord`

Returns the full refund record. `caller` must authenticate and be the payer,
the merchant, or an admin.

**Errors**: `RefundNotFound`, `PaymentNotFound`, `Unauthorized`

---

#### `get_refund_page(cursor, limit) → RefundPage`

Returns a paginated, cursor-based page of refunds. This replaces the former
`get_all_refunds`, which loaded the entire refund list into memory in a single
call and has been **removed** (SC-052). Clients that previously called
`get_all_refunds` must migrate to `get_refund_page`, iterating until
`next_cursor` is `null`.

| Parameter | Type            | Notes |
|---|---|---|
| `cursor`  | `Option<Bytes>` | `null` for first page |
| `limit`   | `u32`           | Max 100 |

**Returns**: `RefundPage`

**Errors**: `InvalidInput` (limit out of range or malformed cursor)

> **Migration**: `get_all_refunds` is deprecated and no longer available. To
> fetch all refunds, loop over `get_refund_page`:
>
> ```typescript
> let cursor: Uint8Array | null = null;
> const all: RefundRecord[] = [];
> do {
>   const page = await contract.getRefundPage(cursor, 100);
>   all.push(...page.records);
>   cursor = page.next_cursor;
> } while (cursor !== null);
> ```

---

### Multi-Signature Payments

`required_signers` is capped at `storage::MAX_SIGNERS` (10). A list that is
empty, exceeds this cap, or contains duplicate addresses is rejected with
`PaymentError::InvalidInput`. The cap bounds signature-list storage growth
and keeps `sign_multisig_payment`/`execute_multisig_payment` within Soroban
resource limits.

#### `initiate_multisig_payment(initiator, payment_id, order, required_signers)`

#### `sign_multisig_payment(signer: Address, payment_id: Bytes)`

**Errors**: `MultisigAlreadySigned` (idempotent)

#### `execute_multisig_payment(executor: Address, payment_id: Bytes)`

Executes once all required signers have signed.

**Errors**: `MultisigAlreadyExecuted` (idempotent), `InsufficientSignatures`

---

### Admin Config

#### `archive_payment_record(admin: Address, order_id: Bytes)`

Removes a payment from hot storage. Preserves a tombstone to prevent replay.

#### `cleanup_expired_payments(admin: Address)`

Removes payments older than the configured cleanup period.

#### `set_payment_cleanup_period(admin: Address, period: u64)`

Default: `7,776,000` seconds (90 days).

---

#### `set_refund_window(admin: Address, window_secs: u64, grace_buffer_secs: u64)`

Admin only. Updates the refund window and grace buffer stored in contract
instance storage. Previously these were compile-time constants
(`REFUND_WINDOW`, `REFUND_GRACE_BUFFER`) that required a full redeployment to
change (SC-055).

| Parameter           | Type     | Notes |
|---|---|---|
| `admin`             | `Address`| Must be the contract admin |
| `window_secs`       | `u64`    | Refund window in seconds |
| `grace_buffer_secs` | `u64`    | Grace buffer added to the window, in seconds |

**Defaults** (applied on first access when no value has been set):

| Setting             | Default value | Equivalent |
|---|---|---|
| `window_secs`       | `2,592,000`   | 30 days |
| `grace_buffer_secs` | `3,600`       | 1 hour |

**Bounds validation**:

- `window_secs` must be greater than `0` and at most `31,536,000` seconds (365 days).
- `grace_buffer_secs` must be at most `604,800` seconds (7 days).

**Errors**: `Unauthorized` (caller is not admin), `InvalidInput` (value out of bounds)

---

## Events

Events are emitted as Soroban contract events and can be retrieved from the
Stellar Horizon API or an event indexer.

### `admin_set`

Emitted by `set_admin`.

| Field   | Type      |
|---|---|
| `admin` | `Address` |

---

### `merchant_registered`

Emitted by `register_merchant`.

| Field              | Type               |
|---|---|
| `merchant_address` | `Address`          |
| `name`             | `String`           |
| `category`         | `MerchantCategory` |

---

### `merchant_deactivated`

Emitted by `deactivate_merchant`.

| Field              | Type      |
|---|---|
| `merchant_address` | `Address` |
| `caller`           | `Address` |

---

### `merchant_tier_changed`

Emitted by `set_merchant_tier` (SC-056).

| Field              | Type           |
|---|---|
| `merchant_address` | `Address`      |
| `old_tier`         | `MerchantTier` |
| `new_tier`         | `MerchantTier` |
| `changed_by`       | `Address`      |

---

### `payment_processed`

Emitted by `process_payment_with_signature`.

| Field              | Type      |
|---|---|
| `order_id`         | `Bytes`   |
| `merchant_address` | `Address` |
| `payer`            | `Address` |
| `token`            | `Address` |
| `amount`           | `i128`    |

---

### `refund_initiated`

Emitted by `initiate_refund`.

| Field          | Type      |
|---|---|
| `refund_id`    | `Bytes`   |
| `order_id`     | `Bytes`   |
| `amount`       | `i128`    |
| `initiated_by` | `Address` |

---

### `refund_approved`

Emitted by `approve_refund`.

| Field       | Type      |
|---|---|
| `refund_id` | `Bytes`   |
| `caller`    | `Address` |

---

### `refund_rejected`

Emitted by `reject_refund`.

| Field       | Type      |
|---|---|
| `refund_id` | `Bytes`   |
| `caller`    | `Address` |

---

### `refund_executed`

Emitted by `execute_refund`.

| Field       | Type   |
|---|---|
| `refund_id` | `Bytes` |
| `amount`    | `i128`  |

---

### `multisig_initiated`

Emitted by `initiate_multisig_payment`.

| Field              | Type           |
|---|---|
| `payment_id`       | `Bytes`        |
| `initiator`        | `Address`      |
| `required_signers` | `Vec<Address>` |

---

### `multisig_signed`

Emitted by `sign_multisig_payment`.

| Field        | Type      |
|---|---|
| `payment_id` | `Bytes`   |
| `signer`     | `Address` |

---

### `multisig_executed`

Emitted by `execute_multisig_payment`.

| Field        | Type      |
|---|---|
| `payment_id` | `Bytes`   |
| `executor`   | `Address` |

---

### `contract_upgraded`

Emitted by `upgrade`.

| Field          | Type         |
|---|---|
| `new_wasm_hash`| `BytesN<32>` |

---

## Error Codes

| Code | Name                          | Description                                              | Idempotent? |
|---|---|---|---|
| 1    | `Unauthorized`                | Caller lacks permission                                  | No |
| 2    | `AdminAlreadySet`             | Admin already initialised                                | No |
| 10   | `MerchantNotFound`            | Merchant not registered                                  | No |
| 11   | `MerchantAlreadyRegistered`   | Duplicate merchant registration                          | No |
| 12   | `MerchantInactive`            | Merchant is deactivated                                  | No |
| 20   | `PaymentNotFound`             | Order ID not found                                       | No |
| 21   | `PaymentAlreadyExists`        | Duplicate `order_id` — treat as success on retry         | ✅ Yes |
| 22   | `InvalidAmount`               | Amount ≤ 0                                               | No |
| 23   | `InvalidSignature`            | ed25519 signature verification failed                    | No |
| 24   | `PaymentExpired`              | Order past `expires_at`                                  | No |
| 25   | `InsufficientBalance`         | Payer or merchant token balance too low for the transfer | No |
| 30   | `RefundNotFound`              | Refund ID not found                                      | No |
| 31   | `RefundAlreadyExists`         | Duplicate `refund_id` — treat as success on retry        | ✅ Yes |
| 32   | `RefundWindowExpired`         | Past the configured refund window (default 30 days)      | No |
| 33   | `RefundAmountExceedsPayment`  | Cumulative refund > original amount                      | No |
| 34   | `RefundNotApproved`           | Refund not in Approved state                             | No |
| 35   | `RefundAlreadyCompleted`      | Refund already completed or rejected                     | No |
| 40   | `MultisigNotFound`            | Multisig payment not found                               | No |
| 41   | `MultisigAlreadySigned`       | Signer already signed — treat as success on retry        | ✅ Yes |
| 42   | `MultisigAlreadyExecuted`     | Payment already executed — treat as success on retry     | ✅ Yes |
| 43   | `InsufficientSignatures`      | Not all required signers have signed                     | No |
| 50   | `InvalidInput`                | General input validation failure                         | No |

---

## HTTP Error Response Format

All Pulsar Node.js/Express services return errors using a single, standard
envelope. Clients can rely on this shape for every error path — validation
failures, authentication errors, contract errors, and unexpected exceptions.

### Schema

```jsonc
{
  "error": {
    "code": "string",       // stable, machine-readable error code
    "message": "string",    // human-readable description
    "requestId": "string"   // optional; correlates with server logs
  }
}
```

| Field       | Type     | Required | Description |
|---|---|---|---|
| `error`             | `object` | ✅ | Container for the error payload |
| `error.code`        | `string` | ✅ | Stable identifier (see table below). Safe to branch on. |
| `error.message`     | `string` | ✅ | Human-readable message. Do **not** parse this. |
| `error.requestId`   | `string` | ❌ | Request correlation ID (also returned in the `X-Request-Id` response header when available). Include it when reporting issues. |

> **Note**: The top-level response body contains **only** the `error` key.
> Legacy shapes such as `{ "message": "..." }` or `{ "error": "..." }` are
> deprecated and will be removed.

### Example responses

**Validation error (HTTP 400)**

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "amount must be greater than zero",
    "requestId": "b1e6c2f0-8a4d-4c1e-9f2a-3d5e7c9a1b2f"
  }
}
```

**Contract error (HTTP 400)**

```json
{
  "error": {
    "code": "PAYMENT_ALREADY_EXISTS",
    "message": "Payment with this order_id has already been processed",
    "requestId": "b1e6c2f0-8a4d-4c1e-9f2a-3d5e7c9a1b2f"
  }
}
```

**Unexpected server error (HTTP 500)**

```json
{
  "error": {
    "code": "INTERNAL_ERROR",
    "message": "An unexpected error occurred",
    "requestId": "b1e6c2f0-8a4d-4c1e-9f2a-3d5e7c9a1b2f"
  }
}
```

### Common error codes

| `error.code`                  | HTTP status | Description |
|---|---|---|
| `VALIDATION_ERROR`            | 400 | Request body/query failed validation |
| `UNAUTHORIZED`                | 401 | Missing or invalid authentication |
| `FORBIDDEN`                   | 403 | Authenticated but not permitted |
| `NOT_FOUND`                   | 404 | Resource does not exist |
| `CONFLICT`                    | 409 | Request conflicts with current state |
| `RATE_LIMITED`                | 429 | Too many requests |
| `INTERNAL_ERROR`              | 500 | Unexpected server-side failure |
| `SERVICE_UNAVAILABLE`         | 503 | Upstream dependency unavailable |

Contract errors (see [Error Codes](#error-codes)) are surfaced with their
`SCREAMING_SNAKE_CASE` names, e.g. `MERCHANT_NOT_FOUND`,
`PAYMENT_ALREADY_EXISTS`, `REFUND_WINDOW_EXPIRED`, `INSUFFICIENT_SIGNATURES`.

### Stack traces and production safety

Stack traces are **never** included in HTTP error responses when
`NODE_ENV=production`. In non-production environments a `stack` field may be
appended under `error` for debugging, but clients must not depend on it:

```jsonc
// Development only — never present in production
{
  "error": {
    "code": "INTERNAL_ERROR",
    "message": "An unexpected error occurred",
    "requestId": "b1e6c2f0-8a4d-4c1e-9f2a-3d5e7c9a1b2f",
    "stack": "Error: ...\n    at ..."
  }
}
```

### Client handling guidance

```typescript
async function callApi<T>(fn: () => Promise<Response>): Promise<T> {
  const res = await fn();
  if (!res.ok) {
    const body = await res.json().catch(() => null);
    const err = body?.error ?? { code: 'UNKNOWN', message: res.statusText };
    // Branch on err.code, never on err.message
    throw Object.assign(new Error(err.message), {
      code: err.code,
      requestId: err.requestId,
      status: res.status,
    });
  }
  return res.json() as Promise<T>;
}
```

---

## TypeScript SDK

The `@pulsar-contracts/sdk` package provides helpers for building and signing
`PaymentOrder` structs off-chain before submitting to the contract.

### Installation

```bash
npm install @pulsar-contracts/sdk
```

### Quick start

```typescript
import { createOrder, signOrder, getPublicKey, processPaymentIdempotent } from '@pulsar-contracts/sdk';

// 1. Build the order
const order = createOrder({
  orderId: 'ORDER-001',
  merchantAddress: 'G...',
  payer: 'G...',
  token: 'C...',
  amount: 1000n,
  description: 'Coffee purchase',
  expiresAt: 0n, // 0 = no expiry
});

// 2. Sign with merchant ed25519 private key (32-byte seed)
const signature = signOrder(order, privateKeySeed);

// 3. Get matching public key (pass to process_payment_with_signature)
const merchantPublicKey = getPublicKey(privateKeySeed);

// 4. Submit with idempotency handling
const result = await processPaymentIdempotent(
  (payload) => apiClient.processPayment(payload),
  { payer, order, signature, merchantPublicKey },
);
console.log(result.alreadyExisted ? 'Duplicate (safe)' : 'New payment');
```

For full SDK documentation see [`sdk/README.md`](../sdk/README.md).

For idempotency guidance see [`docs/IDEMPOTENCY_GUIDE.md`](./IDEMPOTENCY_GUIDE.md).

---

## HTTP API (Off-Chain Services)

The sections below document the HTTP services that sit alongside the contract:
the API gateway (`api/`), the analytics service (`services/analytics-service/`),
and the webhook service (`services/webhook/`).

Unless stated otherwise:

- All request and response bodies are JSON (`Content-Type: application/json`).
- Errors use the shape `{ "error": "<message>" }` with the HTTP status codes
  listed per endpoint.
- Amounts are serialised as strings to avoid precision loss on `i128` values.

### API Versioning

All merchant and payment routes are versioned under `/api/v1/`. The unversioned
`/api/...` paths are **not** supported and will return `404`. When a breaking
change is required, a new version (`/api/v2/`) is introduced and the previous
version is kept available for a **6-month overlap period** before being
removed. Clients should discover supported versions via the meta endpoint
below rather than hard-coding assumptions about the current version.

#### `GET /api`

Meta endpoint listing the supported API versions and their deprecation dates.
This endpoint is **not** versioned and is always available.

**Response `200 OK`**

```json
{
  "versions": [
    {
      "version": "v1",
      "status": "current",
      "basePath": "/api/v1",
      "deprecated": false,
      "deprecationDate": null,
      "sunsetDate": null
    }
  ]
}
```

| Field             | Type              | Description |
|---|---|---|
| `versions`        | `object[]`        | All currently supported API versions |
| `version`         | `string`          | Version identifier, e.g. `v1` |
| `status`          | `string`          | `current` \| `deprecated` |
| `basePath`        | `string`          | Base path for the version, e.g. `/api/v1` |
| `deprecated`      | `boolean`         | `true` once the version is deprecated |
| `deprecationDate` | `string \| null`  | ISO-8601 date the version was deprecated, `null` if current |
| `sunsetDate`      | `string \| null`  | ISO-8601 date the version will be removed (6 months after deprecation), `null` if current |

When `v2` is introduced, `v1` remains available for 6 months and the response
will list both versions, e.g.:

```json
{
  "versions": [
    {
      "version": "v2",
      "status": "current",
      "basePath": "/api/v2",
      "deprecated": false,
      "deprecationDate": null,
      "sunsetDate": null
    },
    {
      "version": "v1",
      "status": "deprecated",
      "basePath": "/api/v1",
      "deprecated": true,
      "deprecationDate": "2025-01-01",
      "sunsetDate": "2025-07-01"
    }
  ]
}
```

---

### Health Endpoints

#### `GET /health`

Liveness probe exposed by the API gateway (`api/src/server.js`).

**Response `200 OK`**

```json
{ "status": "ok", "uptime": 1234.56 }
```

#### `GET /health` (analytics service)

The analytics service exposes the same liveness contract.

**Response `200 OK`**

```json
{ "status": "ok" }
```

---

### Merchant Routes

Base path: `/api/v1/merchants` (`api/src/routes/merchants.js`).

#### `GET /api/v1/merchants/:address`

Returns the merchant record for `address`.

**Path parameters**

| Name      | Type     | Description |
|---|---|---|
| `address` | `string` | Stellar merchant address |

**Response `200 OK`**

```json
{
  "address": "G...",
  "name": "Acme Coffee",
  "description": "Coffee shop",
  "contactInfo": "hello@acme.example",
  "category": "Food",
  "active": true,
  "registeredAt": "1700000000",
  "signingPublicKey": null
}
```

**Errors**: `404` merchant not found.

---

#### `GET /api/v1/merchants/:address/payments`

Paginated payment history for a merchant. Query parameters mirror
`get_merchant_payment_history` on the contract.

**Query parameters**

| Name         | Type     | Default      | Description |
|---|---|---|---|
| `cursor`     | `string` | —            | Opaque pagination cursor (base64) |
| `limit`      | `number` | `20`         | Page size, max `100` |
| `dateStart`  | `number` | —            | Unix timestamp (seconds) |
| `dateEnd`    | `number` | —            | Unix timestamp (seconds) |
| `amountMin`  | `string` | —            | Minimum amount (`i128` as string) |
| `amountMax`  | `string` | —            | Maximum amount (`i128` as string) |
| `tokens`     | `string` | —            | Comma-separated token addresses |
| `status`     | `string` | `Any`        | `Any` \| `Completed` \| `PartiallyRefunded` \| `FullyRefunded` |
| `sortField`  | `string` | `Date`       | `Date` \| `Amount` |
| `sortOrder`  | `string` | `Descending` | `Ascending` \| `Descending` |

**Response `200 OK`**

```json
{
  "records": [ /* PaymentRecord[] */ ],
  "nextCursor": "eyJvZmZzZXQiOjIwfQ==",
  "total": 42
}
```

`nextCursor` is `null` on the last page.

**Errors**: `400` invalid query parameter, `404` merchant not found.

---

### Payment Routes

Base path: `/api/v1/payments` (`api/src/routes/payments.js`).

#### `GET /api/v1/payments/:orderId`

Returns a single payment record. `orderId` is the hex-encoded `Bytes` order ID.

**Response `200 OK`**

```json
{
  "orderId": "4f524445522d303031",
  "merchantAddress": "G...",
  "payer": "G...",
  "token": "C...",
  "amount": "1000",
  "refundedAmount": "0",
  "pendingRefundAmount": "0",
  "status": "Completed",
  "paidAt": "1700000000",
  "description": "Coffee purchase"
}
```

**Errors**: `404` payment not found.

---

#### `POST /api/v1/payments`

Submits a signed payment order to the contract.

**Request body**

| Field               | Type     | Required | Description |
|---|---|---|---|
| `payer`             | `string` | yes      | Payer address |
| `order`             | `object` | yes      | `PaymentOrder` (see [Data Types](#paymentorder-struct)) |
| `signature`         | `string` | yes      | Hex-encoded 64-byte ed25519 signature |
| `merchantPublicKey` | `string` | yes      | Hex-encoded 32-byte ed25519 public key |

**Response `201 Created`**

```json
{ "orderId": "4f524445522d303031", "status": "Completed" }
```

A duplicate `orderId` returns `200 OK` with `"alreadyExisted": true` rather than
an error (idempotent retry semantics).

**Errors**: `400` invalid body, `422` contract rejected the payment
(`InvalidSignature`, `PaymentExpired`, `InvalidAmount`, …).

---

### Analytics Service

Base path: `/analytics` (`services/analytics-service/src/api.ts`). All
endpoints accept an optional `merchant` query parameter to scope results to a
single merchant; omitting it aggregates across all merchants.

#### `GET /analytics/summary`

Aggregate totals for the requested scope.

**Query parameters**

| Name       | Type     | Default | Description |
|---|---|---|---|
| `merchant` | `string` | —       | Merchant address filter |
| `from`     | `number` | —       | Unix timestamp (seconds), inclusive |
| `to`       | `number` | —       | Unix timestamp (seconds), inclusive |

**Response `200 OK`**

```json
{
  "totalPayments": 128,
  "totalVolume": "250000",
  "totalRefunds": 6,
  "totalRefundVolume": "12000",
  "averagePayment": "1953"
}
```

**Errors**: `400` invalid date range.

---

#### `GET /analytics/trends`

Time-bucketed payment volume and counts.

**Query parameters**

| Name       | Type     | Default | Description |
|---|---|---|---|
| `merchant` | `string` | —       | Merchant address filter |
| `from`     | `number` | —       | Unix timestamp (seconds) |
| `to`       | `number` | —       | Unix timestamp (seconds) |
| `interval` | `string` | `day`   | `hour` \| `day` \| `week` \| `month` |

**Response `200 OK`**

```json
{
  "interval": "day",
  "points": [
    { "bucket": "2024-01-01", "payments": 12, "volume": "24000" }
  ],
  "meta": {
    "start": "2024-01-01T00:00:00.000Z",
    "end": "2024-01-31T23:59:59.999Z",
    "record_count": 12
  }
}
```

**Response schema**

| Field             | Type     | Description |
|---|---|---|
| `interval`        | `string` | Bucket size used (`hour` \| `day` \| `week` \| `month`) |
| `points`          | `object[]` | Time buckets: `{ "bucket": string, "payments": number, "volume": string }` |
| `meta`            | `object` | Response metadata describing the queried range |
| `meta.start`      | `string` | ISO-8601 start of the queried range |
| `meta.end`        | `string` | ISO-8601 end of the queried range |
| `meta.record_count` | `number` | Number of records contributing to the response (`0` when no data exists) |

**Empty-state behavior**

When no data exists in the database for the requested date range, the endpoint
does **not** return `404`. Instead it signals an empty result so clients can
distinguish "no data yet" from a bad date range or a broken service:

- `meta.record_count` is `0`, and
- the response includes `"empty": true` (and `points: []`).

```json
{
  "interval": "day",
  "points": [],
  "meta": {
    "start": "2024-01-01T00:00:00.000Z",
    "end": "2024-01-31T23:59:59.999Z",
    "record_count": 0
  },
  "empty": true
}
```

Clients should check `meta.record_count === 0` (or `empty === true`) and render
an empty-state indicator rather than treating the response as an error.

**Errors**: `400` invalid `interval` or date range.

---

#### `GET /analytics/segments`

Groups customers into `low`, `medium` and `high` segments by total spend.

**Query parameters**

| Name            | Type     | Default      | Description |
|---|---|---|---|
| `startDate`     | `string` | `2024-01-01` | Start date (`YYYY-MM-DD`), inclusive |
| `endDate`       | `string` | today        | End date (`YYYY-MM-DD`), inclusive |
| `lowThreshold`  | `number` | `100`        | Spend below this is `low` |
| `highThreshold` | `number` | `1000`       | Spend at or above this is `high`; anything between is `medium` |

A threshold that is omitted keeps its default, and the resulting pair must
satisfy `lowThreshold < highThreshold`.

**Response `200 OK`**

```json
{
  "segments": [
    {
      "segment": "high",
      "customer_count": 4,
      "total_segment_spend": "160000",
      "avg_payments_per_customer": "20"
    }
  ]
}
```

**Errors**: `400` (`INVALID_THRESHOLD`) if a threshold is not a non-negative
number, or `lowThreshold >= highThreshold`.

---

#### `GET /analytics/tokens`

Per-token totals for the requested scope.

**Query parameters**

| Name       | Type     | Default | Description |
|---|---|---|---|
| `merchant` | `string` | —       | Merchant address filter |
| `from`     | `number` | —       | Unix timestamp (seconds) |
| `to`       | `number` | —       | Unix timestamp (seconds) |

**Response `200 OK`**

```json
{
  "tokens": [
    { "token": "C...", "payments": 80, "volume": "160000", "refunds": 3, "refundVolume": "6000" }
  ]
}
```

---

#### `POST /analytics/custom-report`

Runs an ad-hoc report described by the request body.

**Request body**

| Field        | Type       | Required | Description |
|---|---|---|---|
| `merchant`   | `string`   | no       | Merchant address filter |
| `from`       | `number`   | no       | Unix timestamp (seconds) |
| `to`         | `number`   | no       | Unix timestamp (seconds) |
| `metrics`    | `string[]` | yes      | Any of `payments`, `volume`, `refunds`, `refundVolume`, `averagePayment` |
| `groupBy`    | `string`   | no       | `day` \| `week` \| `month` \| `token` \| `merchant` |
| `filters`    | `object`   | no       | `{ "status"?: string, "tokens"?: string[] }` |

**Response `200 OK`**

```json
{
  "rows": [
    { "group": "2024-01-01", "payments": 12, "volume": "24000" }
  ]
}
```

**Errors**: `400` unknown metric or `groupBy` value, `422` invalid filter.

---

### Webhook Registration

Base path: `/webhooks` (`services/webhook/src/api.ts`). Webhooks are delivered
as signed `POST` requests to the registered `url`; each delivery includes an
`X-Pulsar-Signature` header containing an HMAC-SHA256 of the raw body keyed by
the registration's `secret`.

#### `POST /webhooks`

Registers a new webhook endpoint.

**Request body**

| Field     | Type       | Required | Description |
|---|---|---|---|
| `url`     | `string`   | yes      | HTTPS endpoint to deliver events to |
| `events`  | `string[]` | yes      | Event names, e.g. `payment_processed`, `refund_executed` |
| `secret`  | `string`   | no       | Signing secret; generated and returned if omitted |
| `active`  | `boolean`  | no       | Defaults to `true` |

**Response `201 Created`**

```json
{
  "id": "wh_01HXYZ",
  "url": "https://example.com/hooks/pulsar",
  "events": ["payment_processed"],
  "secret": "whsec_...",
  "active": true,
  "createdAt": "2024-01-01T00:00:00.000Z"
}
```

The `secret` is only returned on creation.

**Errors**: `400` missing `url`/`events` or non-HTTPS URL.

---

#### `GET /webhooks`

Lists all registered webhooks. Secrets are redacted.

**Response `200 OK`**

```json
{
  "webhooks": [
    {
      "id": "wh_01HXYZ",
      "url": "https://example.com/hooks/pulsar",
      "events": ["payment_processed"],
      "active": true,
      "createdAt": "2024-01-01T00:00:00.000Z"
    }
  ]
}
```

---

#### `DELETE /webhooks/:id`

Deletes a webhook registration.

**Response `204 No Content`**

**Errors**: `404` webhook not found.

---

### DLQ Admin

Base path: `/admin/dlq` (`services/webhook/src/dlq.ts`). These endpoints manage
the webhook dead-letter queue. They require an admin bearer token
(`Authorization: Bearer <token>`); missing or invalid tokens return `401`.

#### `GET /admin/dlq`

Lists dead-lettered deliveries, newest first.

**Query parameters**

| Name    | Type     | Default | Description |
|---|---|---|---|
| `limit` | `number` | `50`    | Page size, max `200` |
| `cursor`| `string` | —       | Opaque pagination cursor |

**Response `200 OK`**

```json
{
  "entries": [
    {
      "id": "dlq_01HXYZ",
      "webhookId": "wh_01HXYZ",
      "event": "payment_processed",
      "attempts": 5,
      "lastError": "HTTP 500",
      "failedAt": "2024-01-01T00:00:00.000Z"
    }
  ],
  "nextCursor": null
}
```

---

#### `GET /admin/dlq/:id`

Returns a single dead-letter entry including the original payload.

**Response `200 OK`**

```json
{
  "id": "dlq_01HXYZ",
  "webhookId": "wh_01HXYZ",
  "event": "payment_processed",
  "payload": { "orderId": "4f524445522d303031" },
  "attempts": 5,
  "lastError": "HTTP 500",
  "failedAt": "2024-01-01T00:00:00.000Z"
}
```

**Errors**: `404` entry not found.

---

#### `POST /admin/dlq/:id/replay`

Re-delivers the entry to its webhook. On success the entry is removed from the
DLQ; on failure it remains with an incremented `attempts` count.

**Response `200 OK`**

```json
{ "id": "dlq_01HXYZ", "replayed": true, "status": 200 }
```

**Errors**: `404` entry not found, `409` webhook registration no longer exists,
`502` delivery failed.

---

#### `DELETE /admin/dlq/:id`

Permanently discards a dead-letter entry.

**Response `204 No Content`**

**Errors**: `404` entry not found.
