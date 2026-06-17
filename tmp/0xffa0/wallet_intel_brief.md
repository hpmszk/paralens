# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xffa0f7e5db34224ee41c29a3fa1e122c8431027e`
**Chain:** Ethereum Mainnet
**Window:** 2026-04-27 → 2026-05-29 (1000 txs, blocks 24967975–25203824, ~32.9 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **75%**

Supporting evidence:
- 100.0% txs have actor ≠ signer (controller/executor pattern)
- 100.0% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 5 distinct protocols touched (cross-venue activity)
- 93 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 100.0%
- Actor ≠ signer: 100.0% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 57.0
- Unique protocols: 5 | Unique tokens: 21 | Unique actors: 1

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 82.5%
- Cross-pool convergence: 0.0%
- Closed value flow: 2.3%
- Arbitrage-class intents: 100.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- weth — 1000 txs (100.0%)
- uniswap_v3 — 920 txs (92.0%)
- uniswap_v2 — 879 txs (87.9%)
- lido — 11 txs (1.1%)
- rocket_pool — 1 txs (0.1%)

## Token settlement / inventory

Top outflow (settlement candidates):

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (999 pairs analyzed)

## Recurring intent sequences (3-tx)

- `Arbitrage → Arbitrage → Arbitrage` × 998 (e.g. 0x4ec73077d400ce8f19acf06c0753c81fd085885292a5920f15c14ca129bf27c2)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 24967975–24967975, 1 txs — Arbitrage ×1 via weth
- Episode 2: blocks 24968056–24968056, 1 txs — Arbitrage ×1 via weth
- Episode 3: blocks 24968194–24968194, 1 txs — Arbitrage ×1 via weth
- Episode 4: blocks 24968207–24968207, 1 txs — Arbitrage ×1 via weth
- Episode 5: blocks 24968719–24968719, 1 txs — Arbitrage ×1 via weth
- Episode 6: blocks 24968796–24968796, 1 txs — Arbitrage ×1 via weth
- Episode 7: blocks 24968834–24968834, 1 txs — Arbitrage ×1 via weth
- Episode 8: blocks 24968857–24968857, 1 txs — Arbitrage ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
