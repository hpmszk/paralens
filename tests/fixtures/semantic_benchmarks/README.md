# Semantic Benchmark Datasets (Label-Free)

Benchmark corpora for the semantic engine: **transaction discovery only**. Labels come from the *file name* and optional manifest, not from Dune/Flipside. The engine infers strategy independently.

**New here?** See **[RUNBOOK.md](RUNBOOK.md)** for a full step-by-step guide: why tests pass with empty CSVs, how to get tx hashes from Dune and Flipside (free), how to fill the CSVs, and how to run the benchmark runner and regression tests.

## CSV schema

All per-strategy CSVs use the same minimal schema:

| Column          | Required | Description |
|-----------------|----------|-------------|
| `tx_hash`       | Yes      | Transaction hash (with or without `0x` prefix). |
| `chain`         | No       | Chain id or name, e.g. `ethereum`. |
| `protocol_hint`  | No       | Hint for debugging only (e.g. `aave-v2`, `uniswap-v3`). **Not used by classification.** |
| `notes`         | No       | Free-form note (e.g. edge case, manual curation). |

- Header row must be present.
- Empty optional columns are allowed.
- Lines are parsed with a CSV library; fields containing commas must be quoted.

## Folder layout

```
tests/fixtures/semantic_benchmarks/
├── README.md                    # This file
├── flashloan_sample.csv
├── arbitrage_sample.csv
├── simple_swap_sample.csv
├── multihop_swap_sample.csv
├── lp_add_remove_sample.csv
├── liquidation_sample.csv
├── adversarial_cases.csv        # Optional: misclassified / edge cases
├── sql/                         # Versioned Dune/Flipside queries (see below)
│   ├── dune_flashloan_candidates.sql
│   ├── dune_arbitrage_candidates.sql
│   ├── dune_simple_swap_candidates.sql
│   ├── dune_multihop_swap_candidates.sql
│   └── flipside_*.sql
└── manifests/                   # Optional: per-tx expected strategy overrides
    └── expected_strategy.example.json
```

## Expected semantics by file

The *file name* encodes the expected economic narrative for regression tests:

| File                        | Expected (engine should infer) |
|----------------------------|---------------------------------|
| `flashloan_sample.csv`     | Funding = FlashLoan; core strategy often Arbitrage / FlashLoanArbitrage / FlashLoanLiquidation. |
| `arbitrage_sample.csv`     | CoreStrategy = Arbitrage (or SemanticStrategy = Arbitrage / FlashLoanArbitrage). |
| `simple_swap_sample.csv`   | SemanticStrategy = SpotTrade (or CoreStrategy = Swap). |
| `multihop_swap_sample.csv` | MultiHopTrade or multiple Exchange primitives. |
| `lp_add_remove_sample.csv` | LiquidityProvision / LiquidityRemoval. |
| `liquidation_sample.csv`   | SemanticStrategy = Liquidation or FlashLoanLiquidation. |
| `adversarial_cases.csv`    | Per-row expectations via manifest or notes; used for edge-case regression. |

## Optional manifest (per-tx overrides)

For nuanced or adversarial cases, a JSON manifest can map `tx_hash` to expected strategy so regression tests can assert exactly:

- **Path**: `manifests/expected_strategy.json` (or per-dataset, e.g. `manifests/flashloan_expected.json`).
- **Format** (example):

```json
{
  "0xabc...": { "semantic_strategy": "FlashLoanArbitrage", "core_strategy": "Arbitrage" },
  "0xdef...": { "semantic_strategy": "SpotTrade", "core_strategy": "Swap" }
}
```

- Keys: tx hash (normalized to lowercase with `0x`).
- Values: optional `semantic_strategy` (SemanticStrategy enum name), `core_strategy` (CoreStrategy enum name), `funding` (e.g. `FlashLoan`). Unset fields mean “no assertion”.
- If a tx appears in both a CSV and the manifest, the manifest overrides the file-based default for that tx.

## Sourcing data (free only)

- **Dune**: Use saved queries and export small result sets (tx_hash + few columns, LIMIT 200–500) via API or copy/paste; CSV download from UI is not on free tier.
- **Flipside**: Use Studio; unlimited CSV download. Run queries that return only `tx_hash` (and optional columns), then save CSVs here.
- **Etherscan**: Use only for spot-checking; do not use as primary source for bulk discovery.

See `sql/` for versioned query texts and the project plan for update cadence.
