# Paralens — Transaction Intelligence Engine

Paralens is a deterministic, protocol-agnostic transaction intelligence engine for EVM chains (currently oriented around Ethereum mainnet data sources).

It turns raw traces/logs/tx metadata into:

- **Value-flow**: normalized transfers and per-address per-asset deltas
- **Primitives**: protocol-agnostic building blocks (exchange, mint/burn, wrap/unwrap, etc.)
- **Structural classification**: topology/outcome/supply-effect labels
- **Semantic strategy (SCORE v2)**: label-free strategy inference + narrative
- **Optional valuation & PnL (async)**: block-aligned USD valuation, derived metrics, execution quality
- **API response DTO**: a single JSON object designed for frontend consumption

## Where to start

- **Deep spec & roadmap**: `docs/transaction-intelligence-engine.md`
- **Main “one tx” entrypoint**: `src/wallet_query.rs`
- **Public API surface**: `src/lib.rs`
- **API response schema**: `src/api_response.rs`

## Quickstart (single transaction)

Environment variables:

- **Required**: `ENVIO_API_TOKEN` (for HyperSync)
- **Optional**: `HYPERSYNC_URL` (defaults to `https://eth-traces.hypersync.xyz`)
- **Optional**: `ETH_RPC_URL` (enables Layer 7 valuation & PnL)

Run:

```bash
cargo run --bin wallet_query -- <tx_hash>
```

Debug mode (prints internal layers before the JSON output):

```bash
cargo run --bin wallet_query -- --debug <tx_hash>
```

## Offline replay (no network)

Use replay JSON fixtures (see `tests/fixtures/**`):

- `cargo run --bin replay_audit -- --replay tests/fixtures/replay/txs.json`
- `cargo run --bin tx_benchmark_runner -- --replay tests/fixtures/replay/txs.json --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv`

## HTTP API (`bin/server`)

A thin Axum wrapper over the engine for the **transaction** path only (all data
from QuickNode; HyperSync stays with the wallet engine). It is stateless — no
`.paralens_data` cache — and embeds the registry, so it deploys as a single
binary.

```bash
QUICKNODE_RPC_URL=https://your-trace-node cargo run --bin server   # listens on $PORT (default 8080)

curl localhost:8080/health                                         # -> ok
curl -X POST localhost:8080/analyze \
  -H 'content-type: application/json' \
  -d '{"chain":"ethereum","tx_hash":"0x..."}'                      # -> TxReport JSON
```

`POST /analyze` returns the same `TxReport` projection as
`paralens --report-json`. Errors: bad `tx_hash`/unsupported `chain` → `400`;
RPC/analysis failure → `502` (`{"error": "..."}`).

Full endpoint, schema, error, and integration docs:
[`docs/TRANSACTION_API.md`](docs/TRANSACTION_API.md).

## Wallet storage

`fetch_wallet` uses tiered storage:

- Hot path: in-memory `TxEnrichment` built from HyperSync chunks.
- Cold L0 cache: Parquet blobs under `PARALENS_STORAGE_BACKEND` (`local` by
  default, or S3-compatible backends such as R2/Supabase Storage).
- Semantic state: optional Postgres via `DATABASE_URL` for L6 outcomes and
  durable PnL replay state.

Schema v2 is a clean break from the older JSON chunk cache. Existing
`.paralens_data` JSON files are ignored and data is re-fetched into Parquet.

Key env vars:

- `PARALENS_DATA_DIR=.paralens_data`
- `PARALENS_STORAGE_BACKEND=local|s3|r2|supabase`
- `PARALENS_BUCKET`, `PARALENS_S3_ENDPOINT`, `AWS_ACCESS_KEY_ID`,
  `AWS_SECRET_ACCESS_KEY`, `AWS_REGION` for S3-compatible object storage
- `DATABASE_URL` for Postgres persistence and migrations

### Deploy on Railway

`Dockerfile` + `railway.json` build and run `bin/server` only. Set these env vars
on the Railway service:

- `QUICKNODE_RPC_URL` — **required**; a trace + `prestateTracer` capable archive
  endpoint (or `TRACE_RPC_URL` / `CHAINNODES_API_KEY`).
- `ETH_RPC_URL` — optional valuation RPC (defaults to the QuickNode URL).
- `TRACE_PROVIDER_ID=quicknode` — optional; forces the QuickNode `callTracer`
  (`withLog`) config.
- `PORT` — injected automatically by Railway.

Healthcheck path is `/health`.

## Tests

```bash
cargo test
```

