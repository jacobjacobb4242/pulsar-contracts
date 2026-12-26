# Logging and Log Aggregation

Services log to stdout/stderr. Set `LOG_FORMAT=json` in production to get one
JSON object per line on stdout, ready for any log collector.

| Variable | Default | Description |
|---|---|---|
| `LOG_FORMAT` | `text` | `json` enables structured output (via `pino`) |
| `LOG_LEVEL` | `info` | `debug`, `info`, `warn` or `error`; JSON mode only |

This applies to the Node.js services: `api`, `indexer`, `monitoring`,
`webhook` and `analytics`.

## Log schema

| Field | Type | Present | Description |
|---|---|---|---|
| `level` | string | always | `debug`, `info`, `warn`, `error` |
| `time` | string | always | ISO 8601 UTC timestamp |
| `service` | string | always | `api`, `indexer`, `monitoring`, `webhook`, `analytics` |
| `msg` | string | always | Human-readable message |
| `requestId` | string | when known | `X-Request-ID` correlation ID (indexer) |
| `err` | object | on errors | `type`, `message`, `stack` |

```json
{"level":"error","time":"2026-01-01T12:00:00.000Z","service":"indexer","requestId":"6f1c","err":{"type":"Error","message":"timeout","stack":"..."},"msg":"poll failed: timeout"}
```

## Choosing an aggregator

| Option | Good fit | Trade-off |
|---|---|---|
| Loki + Grafana | Kubernetes, self-hosted | You operate the storage |
| CloudWatch Logs | ECS / AWS | AWS only; ingestion is billed by volume |
| Datadog | Logs, metrics and traces in one place | Per-volume SaaS pricing |

### Loki + Grafana

Keep only low-cardinality fields as labels; never label by `requestId`.
Grafana Alloy, added to a pipeline that already discovers your pods:

```alloy
loki.process "pulsar" {
  stage.json {
    expressions = { level = "", service = "", time = "" }
  }
  stage.labels {
    values = { level = "", service = "" }
  }
  stage.timestamp {
    source = "time"
    format = "RFC3339Nano"
  }
  forward_to = [loki.write.default.receiver]
}
```

Query: `{service="webhook", level="error"} | json`

### CloudWatch (ECS)

Use the `awslogs` driver in the task definition. JSON fields are discovered
automatically by Logs Insights.

```json
"logConfiguration": {
  "logDriver": "awslogs",
  "options": {
    "awslogs-group": "/pulsar/webhook",
    "awslogs-region": "us-east-1",
    "awslogs-stream-prefix": "webhook"
  }
}
```

Query:

```
fields @timestamp, service, msg, err.message
| filter level = "error"
| sort @timestamp desc
```

### Datadog

Run the Agent with `DD_LOGS_ENABLED=true` and label each container:

```yaml
labels:
  com.datadoghq.ad.logs: '[{"source":"nodejs","service":"pulsar-webhook"}]'
```

JSON is parsed automatically. In the log pipeline, add a status remapper on
`level`, a date remapper on `time` and a message remapper on `msg`.

Query: `service:webhook status:error`

## Retention

Starting points; adjust them to your own compliance requirements.

| Logs | Searchable | Archive |
|---|---|---|
| Application, `info` and above | 30 days | none |
| Errors | 90 days | 1 year |
| API audit log | 90 days | 1 year or as required |
| `debug` | 3 days | none |

Set retention explicitly: CloudWatch log groups never expire by default, and
Loki only deletes data when the compactor has `retention_enabled: true`.

Never log secret keys, API keys or webhook signing secrets, and restrict access
to the aggregator, since logs can contain wallet addresses.
