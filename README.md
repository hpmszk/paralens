# ParaLens

**Contract intelligence with evidence.** ParaLens explains what an Ethereum or
Base contract does, including the 99% that are not verified, and shows the
bytecode and transactions that prove it. Each answer says whether it is an
observed fact or an inference, how confident it is, and which version of
which classifier produced it.

Design: [Ethereum intelligence infrastructure: research and design](https://claude.ai/artifact/LijRQru557vsP6P7BVtXr6) ·
[Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Decisions](docs/adr/)

## Use it (agents)

The API is live at **https://api.paralens.ai**, paid per call with
[x402](https://www.x402.org/) (USDC on Base).

| For | Where |
| --- | --- |
| Any MCP client | `https://api.paralens.ai/mcp` (streamable HTTP; tools `explain_contract`, `analyze_transaction`, and the free `check_recipient`, `get_feed`) |
| JavaScript | `npm install https://paralens.ai/sdk/paralens-0.1.0.tgz` ([docs](integrations/js/README.md)) |
| Python | `pip install "paralens[pay] @ https://paralens.ai/sdk/paralens-0.1.0-py3-none-any.whl"` ([docs](integrations/python/README.md)) |
| Chat apps that can't pay | `npx -y https://paralens.ai/sdk/paralens-0.1.0.tgz mcp`, a local MCP bridge with a spending cap |
| REST + x402 | [OpenAPI](https://api.paralens.ai/openapi.json), [pricing](https://api.paralens.ai/v1/pricing), [capabilities](https://api.paralens.ai/v1/capabilities) |
| Agent docs | [AGENTS.md](https://api.paralens.ai/AGENTS.md), [llms.txt](https://api.paralens.ai/llms.txt), [Agent Skill](integrations/skill/paralens/SKILL.md) |
| Example paying client | [integrations/examples/x402-client](integrations/examples/x402-client) |
| Operating it | [docs/agent-api/](docs/agent-api/README.md) |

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

ParaLens is a set of reusable crates grouped by what they know about. Each one
is a library that other projects can depend on by path or by git.

| Folder | Package | Role |
| --- | --- | --- |
| **Transaction intelligence** | | |
| `crates/txn` | `paralens-txn` | The L0 to L6 engine: what moved in a transaction and what it means ([README](crates/txn/README.md)) |
| **Wallet intelligence** | | |
| `crates/twins` | `paralens-twins` | Address poisoning: lookalike addresses planted after a payment; `paralens twins follow` publishes it live |
| `crates/wallet` | `paralens-wallet` | Position accounting and PnL, reconciliation, wallet reports ([README](crates/wallet/README.md)) |
| **Smart contract intelligence** | | |
| `crates/contract/bytecode` | `paralens-bytecode` | Runtime bytecode analysis: selectors, interfaces, proxies, fingerprints |
| `crates/contract/classify` | `paralens-classify` | `classify.rules` (bytecode) and `classify.behaviour` (drainer signal) |
| `crates/contract/findings` | `paralens-findings` | The findings schema: basis, evidence, producer, closed family vocabulary |
| `crates/contract/eval` | `paralens-eval` | Labelled set, scoring, the no-regression gate |
| `crates/contract/feed` | `paralens-feed` | The daily family feed |
| **Incentive intelligence** | | |
| `crates/incentives` | `paralens-incentives` | Merkl ingestion, positions from transfer logs, program economics ([README](crates/incentives/README.md)) |
| **Data platform** | | |
| `crates/platform/facts` | `paralens-facts` | Immutable Parquet fact store: blocks, transactions, logs, traces, contracts |
| `crates/platform/extract` | `paralens-extract` | Sources (JSON-RPC, HyperSync, BigQuery, cryo), backfill, tip follower |
| `crates/platform/decode` | `paralens-decode` | Token transfers, approvals and proxy upgrades decoded from logs |
| `crates/platform/features` | `paralens-features` | Per-partition activity features and approved pulls |
| `crates/platform/jobs` | `paralens-jobs` | Versioned job runner, findings store, served-version index |
| `crates/platform/warehouse` | `paralens-warehouse` | ClickHouse schema and load-once loader |
| `crates/platform/api` | `paralens-api` | REST, MCP and x402 over one explanation object |
| `crates/platform/telemetry` | `paralens-telemetry` | Prometheus metrics |
| **Kernel** | | |
| `crates/kernel/verify` | `paralens-verify` | Verification kernel: content ids, chain identity, bounds, lineage, seals |
| `crates/kernel/chaindata` | `paralens-chaindata` | Chain data providers and trace normalization |
| `apps/cli` | `paralens` | The command line: `inspect`, `fetch-code`, `eval`, and the pipeline |

Using a crate from another project:

```toml
[dependencies]
paralens-txn = { git = "https://github.com/hpmszk/paralens" }
```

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

Every earlier project is kept whole on its own branch. The reusable engines
from them are crates in this workspace; the rest stays on the branch.

| Branch | What it holds |
| --- | --- |
| `archive/paralens-txn-engine` | The engine's apps (HTTP server, CLI binaries, web) and docs. Its crates now live in `crates/txn`, `crates/wallet` and `crates/incentives`. Tag `failed/txn-engine-2026-12-12` |
| `archive/incentives` | Same commit as above, kept for the incentives decision record. Tag `failed/incentives-2026-12-12` |
| `archive/live-site-2026-12` | The old Next.js site (Vercel, retired 2026-12-18; paralens.ai is now a static page from `deploy/site`) |
| `archive/protocol-pnl-smart-money` | Protocol intelligence, portfolio PnL and smart-money pipelines |
| `archive/tripwire-sentry` | Tripwire risk engine and wallet sentry reports |
| `archive/tie-strip`, `archive/strip-pnl-protocol` | Trading Intelligence Engine and protocol/PnL cleanup work |
| `archive/main-backup`, `archive/feature-*`, `archive/issue-34-l4-gas-payer` | Early baselines and small experiments |

To reuse something: `git checkout archive/<branch> -- <path>`. Never merge an archive branch.

## License

Dual-licensed: AGPL-3.0-only, or a commercial license from the copyright
holder. See [LICENSE](LICENSE) and [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md).
Contributions need the [CLA](CLA.md).
