# ParaLens

**Contract intelligence with evidence.** ParaLens explains what an Ethereum or
Base contract does, including the 99% that are not verified, and shows the
bytecode and transactions that prove it. Each answer says whether it is an
observed fact or an inference, how confident it is, and which version of
which classifier produced it.

Design: [Ethereum intelligence infrastructure: research and design](https://claude.ai/artifact/LijRQru557vsP6P7BVtXr6) ·
[Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Decisions](docs/adr/)

## Status: Phase 0, proving it

The foundation is in place: the findings schema, bytecode analysis, a
rules-based classifier (v0), and an evaluation gate that runs on every pull
request. The labelled evaluation set is empty; filling it is the next job
(see [`eval/README.md`](eval/README.md)). No archive node until Gate 1: a
paying buyer and 90% measured precision.

## Try it

```bash
cp .env.example .env        # set ETH_RPC_URL (and BASE_RPC_URL for chain 8453)

cargo run -p paralens -- inspect 0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2   # WETH
cargo run -p paralens -- inspect @runtime.hex                                 # any bytecode
cargo run -p paralens -- eval run                                             # the gate
```

`inspect` reads the contract at the latest block from an endpoint whose chain
id has been checked, and prints the analysis (selectors, interfaces, proxy
pattern, fingerprints) and any finding.

## Workspace

| Path | Package | Role |
| --- | --- | --- |
| `apps/cli` | `paralens` | The command line: `inspect`, `fetch-code`, `eval`, and the pipeline (`extract`, `decode`, `features`, `jobs`, `feed`, `warehouse`, `serve`, `x402`) |
| `crates/facts` | `paralens-facts` | Immutable Parquet fact store: blocks, transactions, logs, traces, contracts |
| `crates/extract` | `paralens-extract` | Sources (JSON-RPC, HyperSync, BigQuery, cryo), backfill, tip follower with reorg handling |
| `crates/decode` | `paralens-decode` | Token transfers, approvals and proxy upgrades decoded from logs |
| `crates/features` | `paralens-features` | Per-partition activity features and approved pulls |
| `crates/jobs` | `paralens-jobs` | Versioned job runner, findings store, served-version index |
| `crates/findings` | `paralens-findings` | The findings schema: basis, evidence, producer, closed family vocabulary |
| `crates/bytecode` | `paralens-bytecode` | Runtime bytecode analysis |
| `crates/classify` | `paralens-classify` | `classify.rules` (bytecode) and `classify.behaviour` (drainer signal) |
| `crates/eval` | `paralens-eval` | Labelled set, scoring, the no-regression gate |
| `crates/feed` | `paralens-feed` | The daily family feed |
| `crates/warehouse` | `paralens-warehouse` | ClickHouse schema and load-once loader |
| `crates/api` | `paralens-api` | REST, MCP and x402 over one explanation object |
| `crates/telemetry` | `paralens-telemetry` | Prometheus metrics |
| `crates/chaindata` | `paralens-chaindata` | Earlier chain data layer (providers, trace normalization) |
| `crates/verify` | `paralens-verify` | Verification kernel: content ids, chain identity, seals |

The architecture is in [docs/architecture/](docs/architecture/README.md);
deployment files are in [deploy/](deploy/).

## Development

```bash
scripts/ci-local.sh         # everything CI runs, in the same order
```

CI runs formatting, clippy, tests, docs, a supply-chain check (cargo-deny),
the evaluation gate, the ClickHouse warehouse tests and a container build on
every pull request; `ci-ok` is the required check. Tagging `vX.Y.Z` releases
the CLI for Linux and macOS and pushes the image to GHCR. See
[CONTRIBUTING.md](CONTRIBUTING.md).

## Earlier projects (archived, not deleted)

Every earlier project is kept whole on its own branch. `main` carries their
history but not their code.

| Branch | What it holds |
| --- | --- |
| `archive/paralens-txn-engine` | Transaction classification engine (L0–L6), wallet analytics, tx API, docs. Tag `failed/txn-engine-2026-12-12` |
| `archive/incentives` | Incentive measurement on Merkl. Same commit as above. Tag `failed/incentives-2026-12-12` |
| `archive/live-site-2026-12` | What paralens.ai deploys from |
| `archive/protocol-pnl-smart-money` | Protocol intelligence, portfolio PnL and smart-money pipelines |
| `archive/tripwire-sentry` | Tripwire risk engine and wallet sentry reports |
| `archive/tie-strip`, `archive/strip-pnl-protocol` | Trading Intelligence Engine and protocol/PnL cleanup work |
| `archive/main-backup`, `archive/feature-*`, `archive/issue-34-l4-gas-payer` | Early baselines and small experiments |

To reuse something: `git checkout archive/<branch> -- <path>`. Never merge an archive branch.

## License

Dual-licensed: AGPL-3.0-only, or a commercial license from the copyright
holder. See [LICENSE](LICENSE) and [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md).
Contributions need the [CLA](CLA.md).
