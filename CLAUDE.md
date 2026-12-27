# ParaLens — Engineering Guide (read this first)

ParaLens is building **contract intelligence with evidence**: explain what any
Ethereum or Base contract does, verified or not, with the bytecode and
transactions that prove it. The design is the doc
[Ethereum intelligence infrastructure: research and design](https://claude.ai/artifact/LijRQru557vsP6P7BVtXr6);
`docs/ARCHITECTURE.md`, `docs/ROADMAP.md` and `docs/adr/` are its in-repo form.
We are in **Phase 0**: no archive node, BigQuery plus RPC, and the labelled
evaluation set comes first.

## Workspace

Cargo workspace, virtual root, dependencies point downward only. Crates are
grouped by domain: `crates/txn`, `crates/wallet`, `crates/contract/*`,
`crates/incentives`, `crates/platform/*`, `crates/kernel/*`. Shared
versions live in `[workspace.dependencies]`; every crate inherits
`[workspace.package]` and `[lints]`.

| Crate | Lib | Role |
| --- | --- | --- |
| `apps/cli` | bin `paralens` | `inspect`, `fetch-code`, `eval`, and the pipeline: `extract`, `decode`, `features`, `jobs`, `feed`, `warehouse`, `serve`, `twins`, `x402` |
| `crates/txn` | `paralens_txn` | Transaction intelligence: the L0–L6 engine (from `archive/paralens-txn-engine`) |
| `crates/twins` | `paralens_twins` | Address poisoning: lookalike addresses planted after a payment; `paralens twins follow` publishes it live |
| `crates/wallet` | `paralens_wallet` | Wallet intelligence: positions, PnL, reconciliation, reports |
| `crates/incentives` | `paralens_incentives` | Incentive intelligence: Merkl ingestion and program economics |
| `crates/platform/api` | `paralens_api` | One explanation object behind REST, MCP (2025-03-26 to 2026-07-28) and x402 v2; free `check_recipient`. Clients: `integrations/js`, `integrations/python`, published by `scripts/build-sdk.sh` |
| `crates/contract/feed` | `paralens_feed` | Daily family feed: a UTC day's deployments grouped by skeleton |
| `crates/platform/warehouse` | `paralens_warehouse` | ClickHouse DDL from the Parquet column lists; load-once loader |
| `crates/platform/jobs` | `paralens_jobs` | `Job` trait, runner with the rerun check, findings store, `serving.json` index |
| `crates/platform/features` | `paralens_features` | `contract_activity`, `address_activity`, `approved_pulls` |
| `crates/platform/decode` | `paralens_decode` | Token transfers, approvals, proxy upgrades from logs |
| `crates/platform/extract` | `paralens_extract` | Sources (RPC, HyperSync, BigQuery, cryo), backfill, tip follower |
| `crates/platform/facts` | `paralens_facts` | Immutable Parquet fact store, validation, manifests |
| `crates/platform/telemetry` | `paralens_telemetry` | Prometheus registry and `/metrics` |
| `crates/contract/eval` | `paralens_eval` | Label format (`labels`), scoring (`score`), the no-regression gate (`gate`) |
| `crates/contract/classify` | `paralens_classify` | `rules` = `classify.rules` (bytecode, observed only); `behaviour` = `classify.behaviour` (drainer, inferred, uncalibrated) |
| `crates/contract/bytecode` | `paralens_bytecode` | `disasm`, `metadata`, `selectors`, `interfaces`, `proxy`, `fingerprint`, `analyze` |
| `crates/contract/findings` | `paralens_findings` | `Finding`, `Family`, `Basis`, `Evidence`, `Producer`, `Confidence` |
| `crates/kernel/chaindata` | `paralens_chaindata` | `ChainProvider` seam, HyperSync/JSON-RPC/fixtures, trace normalization, Parquet storage |
| `crates/kernel/verify` | `paralens_verify` | Content ids, canonical JSON, chain identity (I10), seals, bounds, lineage |

## Rules (enforced in code; keep them that way)

- **Facts are immutable; labels are versioned jobs** (ADR 0001). No job writes
  to fact tables. A change to any rule's output bumps `classify::rules::VERSION`.
- **Findings state their basis, carry evidence, and never name people** (ADR 0002).
  No free-text labels, no person/entity fields, no family that names intent or
  guilt. The wire format is pinned by `findings::tests::wire_format_is_pinned`.
- **Nothing ships that loses to the last version** (ADR 0003). If classifier
  output changes, run `paralens eval run`, then `paralens eval bless` in the
  same PR. Never edit `eval/baseline.json` by hand. Prefer abstaining to guessing.
- **Labels are human work.** Do not invent labels or "fill in" the evaluation
  set from what a classifier outputs; every label needs a note saying how the
  labeller knows (`eval/README.md`).
- **No hardware before Gate 1** (ADR 0004). Phase 0 code must not assume a local archive node.
- **Chain identity (I10).** Read a chain only from an endpoint that reports that
  chain's id (`eth_chainId`). The CLI's `rpc::Client::expect_chain` does this.
- **Never print RPC URLs**: they embed API keys. Strip URLs from errors (`reqwest::Error::without_url`).
- **Tests run offline.** No network or env vars in `cargo test`. Live checks
  go through the CLI with `.env`.
- **Verify-kernel wire formats are frozen** (`trust::tests::source_wire_format_is_unchanged`;
  `serde_json/float_roundtrip` is load-bearing).
- **Generated data stays out of the tree**: `tmp/` (scratch) and `.paralens_data/`
  (raw-data cache) are gitignored. `eval/bytecode/` is the exception: it is the
  pinned evaluation corpus and is committed.

## CI/CD

- `scripts/ci-local.sh` runs exactly what CI runs.
- `.github/workflows/ci.yml`: fmt, clippy `-D warnings`, tests, docs
  (`RUSTDOCFLAGS=-D warnings`), cargo-deny (`deny.toml`), evaluation gate.
  `ci-ok` is the single required check. Also runs weekly for new advisories.
- `.github/workflows/release.yml`: tag `vX.Y.Z` (must equal `[workspace.package] version`)
  reruns CI, builds the CLI for Linux x86_64 and macOS arm64, publishes a release with checksums.
- Rust is pinned in `rust-toolchain.toml` (verify's compile-fail `.stderr`
  snapshots depend on the exact compiler; bump and re-bless together).
- Actions are pinned by commit SHA; Dependabot updates them and cargo deps weekly.
- `deny.toml` license allow-list: add a license only after reading it. Advisory
  exceptions need a reason and an exit plan.

## Earlier projects

All archived on `archive/*` branches (README lists them). Their reusable engines
are already crates here (`txn`, `wallet`, `incentives`). Never merge an archive
branch; copy paths with `git checkout archive/<branch> -- <path>`.

## Production

One OCI VM serves everything from `main`, no Vercel or Railway:
`api.paralens.ai` (the API, x402), `paralens.ai` (static `deploy/site`, `www`
redirects), `analytics.paralens.ai` (Grafana, login). DNS is code on Namecheap
(`deploy/dns/`, `scripts/dns.py`). Runbook: `docs/agent-api/OPERATIONS.md`.
Deploy with `scripts/deploy-api.sh` and `scripts/deploy-analytics.sh`;
payments with `scripts/payments.sh`. Secrets live only in `.env` and
`/opt/*/.env` on the VM; never commit or print them.
