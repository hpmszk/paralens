# ParaLens — Engineering Guide (read this first)

`main` was reset on 2026-12-12 for a new project. The direction is infrastructure that lets agents understand and act on on-chain risk: what happened, what an action will do, what could happen next. It starts from indexing raw chain data. **No specific problem has been chosen yet.** Don't build product features until one is, and don't assume one from the old projects.

## Workspace

A Cargo workspace with a virtual root. Dependencies point downward only, and `paralens-verify` depends on nothing in ParaLens.

| Crate | Path | Lib | Role |
| --- | --- | --- | --- |
| verify | `crates/verify/` | `paralens_verify` | Content ids and canonical JSON (`determinism`), `Claimed<T, C>` vs `Derived<T>` with `Bound` + `Lineage` (`trust`), `Refusal`, the `Sealed` contract, `Finality`, the chain-identity check (`chain`) |
| chaindata | `crates/chaindata/` | `paralens_chaindata` | The `ChainProvider` seam (`ingestion`: HyperSync, Chainnodes/JSON-RPC, fixtures), call-trace clients and normalization (`trace_rpc`), Parquet storage on local disk or object storage (`datastore`), address-history query builders (`wallet_query`) |

`chaindata/src/types.rs` holds the few engine types the data layer needed (`CallType`, `ExecutionFrame`, `BalanceDiff`, two known addresses). They were copied from the archived engine so the crate stands alone.

## Earlier projects are archived, not deleted

The transaction classification engine, wallet analytics, incentives (Merkl) measurement, protocol/PnL/smart-money, Tripwire, TIE and the paralens.ai site all live on `archive/*` branches. Each is pushed to GitHub, and the two most recent projects also have `failed/*` tags. `README.md` lists them.

- Never merge an archive branch into `main`. To reuse something, copy the specific path with `git checkout archive/<branch> -- <path>` and make it compile here.
- paralens.ai (Vercel `apps/web`, Railway's two Rust services) now deploys from `archive/live-site-2026-12`, not `main`. Site fixes go on that branch.

## Rules carried over

- **Tests run offline.** `cargo test --workspace` needs no network and no env vars. Anything live goes behind `.env` (copy `.env.example`).
- **Verify-kernel wire formats are frozen.** `Source` variant order and `{"kind":"trusted_<claimant>"}` serialization are pinned by `trust::tests::source_wire_format_is_unchanged`. Exact float parsing (`serde_json/float_roundtrip`) is load-bearing.
- **Chain identity (I10).** Read a chain only from an endpoint that reports that chain's id (`eth_chainId`). A declared chain is not a measured one.
- **Generated data stays out of the tree.** Write to `tmp/` (scratch) or `.paralens_data/` (local raw-data cache), both gitignored.

## Commands

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy with `-D warnings`, and the tests. `ci-ok` is the single required check. Rust is pinned to 1.98.1 in `rust-toolchain.toml`: the verify crate's compile-fail `.stderr` snapshots depend on the exact compiler, so bump the pin and re-bless them together.
