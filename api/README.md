# Pulsar REST API

REST API wrapper for the Pulsar payment-processing smart contract on Stellar Soroban.

## Setup

```bash
cd api
npm install
```

## Configuration

Set environment variables:

```bash
export CONTRACT_ID=<deployed_contract_id>
export STELLAR_NETWORK=testnet   # or mainnet
export STELLAR_RPC_URL=https://soroban-testnet.stellar.org
export SOURCE_SECRET_KEY=<secret_key_with_funds>
```

Optional circuit breaker settings for Soroban RPC calls:

| Variable | Default | Description |
|---|---|---|
| `RPC_CIRCUIT_FAILURE_THRESHOLD` | `5` | Consecutive RPC failures before the circuit opens |
| `RPC_CIRCUIT_RECOVERY_MS` | `30000` | Time the circuit stays open before a probe is allowed |
| `RPC_TIMEOUT_MS` | `10000` | Per-call timeout; a timeout counts as a failure |

## Run

```bash
npm start
```

### Running in isolation

The API can be run on its own without the rest of the stack. Make sure `CONTRACT_ID`, `STELLAR_NETWORK`, `STELLAR_RPC_URL` and `SOURCE_SECRET_KEY` are set (see [Configuration](#configuration) above), then start the server with `npm start` or `npm run dev`. For per-service commands, example `.env` values and troubleshooting tips, see the [Running Services Individually](../docs/DEVELOPMENT.md#running-services-individually) section of `docs/DEVELOPMENT.md`.

Development mode (auto-restart):

```bash
npm run dev
```

## API Versioning

All resource routes are versioned under `/api/v1/`. Breaking changes to request or response schemas are introduced as a new version (e.g. `/api/v2/`), with the previous version supported for a 6-month overlap period.

**GET /api**

Meta endpoint listing supported API versions along with their status and deprecation dates.

Example response:
```json
{
  "versions": [
    {
      "version": "v1",
      "status": "current",
      "deprecated_at": null,
      "sunset_at": null
    }
  ]
}
```

## Endpoints

### Health

**GET /health**

```json
{ "status": "ok", "circuit": { "sorobanRpc": "closed" } }
```

`circuit.sorobanRpc` is `closed`, `open` or `half_open`. While it is `open`,
endpoints that need the RPC return HTTP 503 with a `Retry-After` header without
contacting it. State transitions are logged.

### Merchants

**POST /api/v1/merchants**

Register a merchant.

Request body:
```json
{
  "merchant_address": "G...",
  "name": "Store Name",
  "description": "Store description",
  "contact_info": "contact@store.com",
  "category": "Retail"
}
```

**GET /api/v1/merchants/:id**

Retrieve merchant information.

### Payments

**POST /api/v1/payments**

Process a payment with signature verification.

Request body:
```json
{
  "payer": "G...",
  "order": {
    "order_id": "ORDER_001",
    "merchant_address": "G...",
    "payer": "G...",
    "token": "C...",
    "amount": "1000",
    "description": "Purchase",
    "expires_at": "0"
  },
  "signature": "hex_encoded_signature"
}
```

**GET /api/v1/payments/:id?caller=G...**

Retrieve a payment record by order ID.

Query parameters:
- `caller` (required): Address requesting the record

**GET /api/v1/payments?merchant=G...**

List merchant payment history with filtering/pagination.

Query parameters:
- `merchant` (required): Merchant address
- `cursor` (optional): Pagination cursor
- `limit` (optional): Max results (default 10). Capped at `MAX_PAGE_SIZE` (default 100). If `limit` exceeds the cap, the request is rejected with HTTP 422.
- `date_start`, `date_end` (optional): Unix timestamp range
- `amount_min`, `amount_max` (optional): Amount range
- `status` (optional): "Any", "Completed", "PartiallyRefunded", "FullyRefunded"
- `sort_field` (optional): "Date" or "Amount"
- `sort_order` (optional): "Ascending" or "Descending"

## Request Body Size Limit

JSON request bodies are limited to **64kb**. Requests with a larger body are rejected with HTTP 413 (Payload Too Large).

## Error Responses

All errors follow the format:

```json
{
  "error": {
    "code": "ErrorCode",
    "message": "Detailed error message"
  }
}
```

HTTP status codes map to contract errors:
- 403: Unauthorized
- 404: Resource not found (Merchant/Payment/Refund/Multisig)
- 409: Resource conflict (AlreadyExists, AlreadyCompleted)
- 413: Request body exceeds the 64kb limit
- 422: Invalid input or state (InvalidAmount, PaymentExpired, RefundWindowExpired, `limit` exceeding `MAX_PAGE_SIZE`, etc.)
- 500: Internal server error
- 503: Soroban RPC circuit is open (`ServiceUnavailable`)
