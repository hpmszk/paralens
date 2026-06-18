# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x1a642f386a5179c81070f12bcf236a44b75c1919`
**Chain:** Ethereum Mainnet
**Window:** 2026-02-27 → 2026-05-29 (1000 txs, blocks 24547310–25203685, ~91.5 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **75%**

Supporting evidence:
- 100.0% txs have actor ≠ signer (controller/executor pattern)
- 100.0% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 5 distinct protocols touched (cross-venue activity)
- 79 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 100.0%
- Actor ≠ signer: 100.0% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 150.0
- Unique protocols: 5 | Unique tokens: 2 | Unique actors: 1

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 95.6%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.0%
- Arbitrage-class intents: 100.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- weth — 1000 txs (100.0%)
- uniswap_v3 — 862 txs (86.2%)
- uniswap_v2 — 691 txs (69.1%)
- lido — 14 txs (1.4%)
- rocket_pool — 1 txs (0.1%)

## Token settlement / inventory

Top outflow (settlement candidates):

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (999 pairs analyzed)

## Recurring intent sequences (3-tx)

- `Arbitrage → Arbitrage → Arbitrage` × 998 (e.g. 0x26120e441b1d75fdfd45e1fe28cbd0f081b5b99d5dd68b3f75cf82419cb7021e)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 24547310–24547333, 3 txs — Arbitrage ×3 via weth
- Episode 2: blocks 24547450–24547459, 2 txs — Arbitrage ×2 via weth
- Episode 3: blocks 24547496–24547496, 1 txs — Arbitrage ×1 via weth
- Episode 4: blocks 24547594–24547598, 2 txs — Arbitrage ×2 via weth
- Episode 5: blocks 24547782–24547782, 1 txs — Arbitrage ×1 via weth
- Episode 6: blocks 24547914–24547924, 2 txs — Arbitrage ×2 via weth
- Episode 7: blocks 24548035–24548035, 1 txs — Arbitrage ×1 via weth
- Episode 8: blocks 24548210–24548210, 1 txs — Arbitrage ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
