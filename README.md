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

## Tests

```bash
cargo test
```

