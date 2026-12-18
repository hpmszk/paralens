# Operations: deployment, warehouse, observability

## Phase 0 (now): no hardware

Everything runs on a laptop or in CI.

| Item | Phase 0 setup |
| --- | --- |
| Facts | HyperSync (with `ENVIO_API_TOKEN`) or the project RPC write Parquet to `.paralens_data/` |
| Contract checks | Live `eth_getCode` |
| Labels | Human work, see `eval/README.md` |
| BigQuery | Optional, contracts only. Needs `BIGQUERY_PROJECT` and `BIGQUERY_ACCESS_TOKEN`; every query is dry-run against the byte cap first |

## Phase 1: Hetzner AX162 (after Gate 1, ADR 0004)

```
┌───────────────────────── AX162 (NVMe RAID-0) ─────────────────────────┐
│ reth (archive) ◀── lighthouse (consensus)                             │
│   │  trace_block / eth_*                                              │
│   ▼                                                                   │
│ paralens extract follow ──▶ /data/facts (Parquet) ──▶ clickhouse      │
│ paralens jobs run (cron)  ──▶ /data/findings       ──▶ clickhouse     │
│ paralens serve (:8080)    ◀── findings index, feeds                   │
│ prometheus + node_exporter ◀── /metrics on each process               │
└───────────────────────────────────────────────────────────────────────┘
```

**Files.** `deploy/docker-compose.yml` runs ClickHouse, `paralens serve` and
`paralens extract follow` against any RPC. The Reth and Lighthouse services
are in `deploy/node/`, kept separate so Phase 0 never starts them.

**Image.** `deploy/Dockerfile` is a multi-stage build that ends in a distroless
(`nonroot`) image with the `paralens` binary, `serving.json` and the eval
baseline. CI builds and runs it on every PR (`image` job). The release
workflow pushes it to `ghcr.io/<owner>/<repo>:<version>` and `:latest` with
plain `docker` commands (no extra third-party actions to pin).

**Pinned images.** ClickHouse `26.8.63.7` (26.8 LTS), Prometheus `v3.5.0`,
Reth `v2.12.1`, Lighthouse `v8.3.3`, `rust:1.98.1-slim-bookworm`,
`gcr.io/distroless/cc-debian12:nonroot`. Each tag was checked to exist on its
registry when written.

**Base.** `deploy/node/` runs no Base node. Base stays on HyperSync
(`base-traces`) and the hosted RPC until op-reth + op-node is decided.

**Pre-merge history.** Reth syncs it from peers, or imports it from era/era1
files when available. *Unconfirmed:* Reth's era import flags at our pinned
Reth version. Check them against `reth import-era --help` when the box exists.

## ClickHouse

The DDL is generated from `paralens-facts` schemas (`paralens warehouse ddl`),
so it cannot drift from the Parquet files.
- Raw tables are `MergeTree`, ordered by their fact key and partitioned by
  `intDiv(block_number, 1000000)`.
- Loading uses ClickHouse's HTTP interface: `INSERT INTO t FORMAT Parquet`,
  with the partition file as the body.
- Every load is recorded in `_paralens_loads` (table, partition, content id),
  so loading the same partition twice is a no-op and a different content id is
  an error. This is the same immutability rule as the fact store.
- 256-bit values are loaded as `String` and exposed through `UInt256` views.

CI runs the warehouse integration test against a ClickHouse service container
(`warehouse` job), and applies the full generated schema for both chains.
Locally the test is `#[ignore]`d (tests stay offline); run it with
`CLICKHOUSE_URL=… cargo test -p paralens-warehouse -- --ignored`.

Findings go to a `findings` table (`ReplacingMergeTree`, keyed by finding id);
reloading them is safe and duplicates collapse on merge (query with `FINAL`).

## Observability

Every long-running process serves `/metrics`.

| Metric | Type | Meaning |
| --- | --- | --- |
| `paralens_tip_lag_blocks{chain}` | gauge | chain head minus last held block (Gate 2: under one minute of blocks) |
| `paralens_finalized_lag_blocks{chain}` | gauge | finalized head minus last immutable partition end |
| `paralens_reorgs_total{chain}` | counter | reorgs handled |
| `paralens_reorg_depth{chain}` | gauge | depth of the last reorg |
| `paralens_partitions_written_total{chain,table}` | counter | immutable partitions written |
| `paralens_source_errors_total{chain,source}` | counter | source call failures after retries |
| `paralens_http_requests_total{route,status}` | counter | API requests |
| `paralens_x402_settlements_total{outcome}` | counter | settle outcomes (`settled`, `failed`) |
| `paralens_x402_rejected_total` | counter | payments refused before or at verify |
| `paralens_mcp_requests_total{method}` | counter | MCP requests |

Logs are structured (`tracing`, filter `PARALENS_LOG`, JSON when `PARALENS_LOG_FORMAT=json`). They never
contain RPC URLs (which embed keys) or the contents of payment payloads.

## Alerts (Prometheus rules in `deploy/prometheus/alerts.yml`)

| Alert | Fires when |
| --- | --- |
| Tip lag | over 5 blocks on Ethereum, or over 30 on Base, for 5 minutes |
| No partitions | no partition written for 2 hours while finalized advances |
| Deep reorg | any reorg deeper than 3 blocks |
| Settlement failures | over 10% of settlements fail over 15 minutes |
