# ParaLens Documentation

Reference documentation for the transaction classification engine. Start with
the [project README](../README.md) for setup and a quickstart.

| Document | Covers |
|----------|--------|
| [transaction-engine.md](transaction-engine.md) | The L0→L6 pipeline in depth: what each layer consumes, produces, and guarantees |
| [wallet-intelligence.md](wallet-intelligence.md) | The wallet layer — FIFO position accounting, reconciliation, behavioral rollups |
| [http-api.md](http-api.md) | The HTTP API and the `TxReport` JSON schema |

Contributor guidance lives in [CONTRIBUTING.md](../CONTRIBUTING.md); the testing
spec and global invariants are in
[`crates/core/tests/docs/L3_TESTING.md`](../crates/core/tests/docs/L3_TESTING.md).
