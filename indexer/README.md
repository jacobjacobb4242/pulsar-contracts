# Pulsar Event Indexer

Off-chain service that streams Pulsar contract events from Stellar's RPC node into PostgreSQL and exposes a REST API for queries.

## Architecture

```
Stellar RPC (getEvents) → Indexer (Node.js) → PostgreSQL → REST API
```

## Setup

### 1. Database

```bash
psql -U postgres -c "CREATE DATABASE pulsar_events;"
psql -U postgres -d pulsar_events -f schema.sql
```

### 2. Environment

```bash
cp .env.example .env
# Edit .env with your CONTRACT_ID, DATABASE_URL and INDEXER_API_KEY
```

| Variable          | Description                                                        |
|-------------------|--------------------------------------------------------------------|
| `CONTRACT_ID`     | Pulsar contract address to index                                   |
| `DATABASE_URL`    | PostgreSQL connection string                                       |
| `INDEXER_API_KEY` | API key required by the REST API (sent as the `x-api-key` header)  |
| `EVENTS_RETENTION_DAYS` | Number of days to retain events in the database before automatic deletion (default: 90) |

### 3. Install & run

```bash
npm install
npm start
```

## Running in isolation

You can run the indexer on its own without starting the rest of the stack. See
[Running Services Individually](../docs/DEVELOPMENT.md#running-services-individually)
in `docs/DEVELOPMENT.md` for the full guide.

Required environment variables (example `.env` values):

```bash
CONTRACT_ID=CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
DATABASE_URL=postgres://postgres:postgres@localhost:5432/pulsar_events
INDEXER_API_KEY=dev-indexer-key
```

## Schema

| Column       | Type        | Description                        |
|--------------|-------------|------------------------------------|
| id           | SERIAL      | Auto-increment primary key         |
| ledger       | BIGINT      | Ledger sequence number             |
| tx_hash      | TEXT        | Transaction hash                   |
| contract_id  | TEXT        | Contract address                   |
| event_type   | TEXT        | Event name (e.g. `payment_processed`) |
| topics       | JSONB       | Full topic array                   |
| value        | JSONB       | Event value payload                |
| created_at   | TIMESTAMPTZ | Row insertion time                 |

## REST API

| Endpoint            | Description                              |
|---------------------|------------------------------------------|
| `GET /events`       | List events (query: `type`, `limit`, `offset`) |
| `GET /events/:type` | List events filtered by type             |

All `/events` endpoints require authentication. Send the key configured in
`INDEXER_API_KEY` via the `x-api-key` header. Requests with a missing or
invalid key are rejected with `HTTP 401 Unauthorized`.

### Example

```bash
# All payment_processed events
curl -H "x-api-key: $INDEXER_API_KEY" \
  http://localhost:3001/events/payment_processed

# Paginated
curl -H "x-api-key: $INDEXER_API_KEY" \
  "http://localhost:3001/events?limit=20&offset=0"
```

## Indexed Event Types

See the [Events table in the main README](../README.md#events) for all emitted event types.
## Data Retention Policy

The events table grows indefinitely as new events are indexed. To prevent excessive storage and query performance degradation, the indexer implements an automatic cleanup job that deletes events older than the configured retention window.

### Configuration

The retention period is controlled by the `EVENTS_RETENTION_DAYS` environment variable (default: 90 days).

**Example**: To keep events for 180 days instead:

```bash
# In .env or as an environment variable
EVENTS_RETENTION_DAYS=180
```

### Cleanup Job

- Runs once per day automatically
- Deletes events where `created_at < NOW() - EVENTS_RETENTION_DAYS`
- Logs the number of deleted rows
- Errors are logged but do not stop the indexer

### Storage Impact

Assuming ~1 KB per event and 1000 events per day:
- 90-day retention ≈ 90 GB
- 180-day retention ≈ 180 GB

Adjust `EVENTS_RETENTION_DAYS` based on your storage capacity and historical analysis requirements.

### Considerations

- **Backups**: Consider the retention period when planning backup and restore strategies (see [DB_BACKUP_STRATEGY.md](../docs/DB_BACKUP_STRATEGY.md))
- **Archival**: For long-term archival, consider exporting events to external storage before deletion
- **Monitoring**: Monitor `events` table size and query performance; adjust retention if needed
