# ParaLens

A fresh start (2026-12-12). The goal: infrastructure that lets software agents act on-chain without guesswork. Before an agent sends a transaction or touches a protocol, it should be able to know what happened today, what that action will do, and what could happen next. Everything on a public chain can be read, so that risk can be computed rather than guessed.

The specific problem is not chosen yet. The first step is the foundation every candidate problem needs: indexing the chain's raw data so it can be queried and measured.

## What is here

| Crate | Package | Role |
| --- | --- | --- |
| `crates/chaindata` | `paralens-chaindata` | Chain data layer: the `ChainProvider` seam, HyperSync and JSON-RPC providers, call-trace normalization, and Parquet storage on disk or object storage |
| `crates/verify` | `paralens-verify` | Verification kernel: content ids, canonical JSON, claimed vs derived values, bounds, lineage, refusals, seals, finality |

Both crates were carried over from earlier work because indexing and verifiable outputs apply to whatever comes next. Nothing else was.

```bash
cargo test --workspace      # offline: no network, no credentials
cp .env.example .env        # only needed for live chain data
```

## Earlier projects (archived, not deleted)

Every earlier project is kept whole on its own branch, pushed to GitHub. `main` carries their history but not their code.

| Branch | What it holds |
| --- | --- |
| `archive/paralens-txn-engine` | Transaction classification engine (L0–L6), wallet analytics, tx API, paralens.ai site and docs. Tag `failed/txn-engine-2026-12-12` |
| `archive/incentives` | Incentive measurement on Merkl: derive/verify/cohort runs, incentives API, sponsor reports. Same commit as above. Tag `failed/incentives-2026-12-12` |
| `archive/live-site-2026-12` | Exactly what paralens.ai deploys today (GitHub `main` before the reset) |
| `archive/protocol-pnl-smart-money` | Protocol intelligence, portfolio PnL and smart-money pipelines, before they were stripped |
| `archive/tripwire-sentry` | Tripwire risk engine and the wallet sentry reports |
| `archive/tie-strip` | Trading Intelligence Engine strip-down work |
| `archive/strip-pnl-protocol` | The cleanup that removed protocol/PnL |
| `archive/main-backup`, `archive/feature-*`, `archive/issue-34-l4-gas-payer` | Early baselines and small experiments |

To bring something back, copy it from its branch deliberately:

```bash
git checkout archive/paralens-txn-engine -- <path>
```

## License

Dual-licensed: AGPL-3.0-only, or a commercial license from the copyright holder. See [LICENSE](LICENSE) and [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md). Contributions need the [CLA](CLA.md).
