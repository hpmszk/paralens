# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x5b43453fce04b92e190f391a83136bfbecedefd1`
**Chain:** Ethereum Mainnet
**Window:** 2026-05-30 → 2026-05-30 (1000 txs, blocks 25207135–25210073, ~0.4 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **85%**

Supporting evidence:
- 100.0% txs have actor ≠ signer (controller/executor pattern)
- 95.6% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 82.7% AggregatedSwap intents (searcher routing)
- 8 distinct protocols touched (cross-venue activity)
- 56 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 100.0%
- Actor ≠ signer: 100.0% | Exactly 1 tx/block: 95.6%
- Median blocks between txs: 2.0
- Unique protocols: 8 | Unique tokens: 143 | Unique actors: 1

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.5%
- Closed value flow: 25.5%
- Arbitrage-class intents: 1.5%
- Aggregated swap intents: 82.7%

## Protocol affinity (top)

- weth — 939 txs (93.9%)
- uniswap_v3 — 880 txs (88.0%)
- uniswap_v4 — 530 txs (53.0%)
- uniswap_v2 — 475 txs (47.5%)
- curve — 94 txs (9.4%)
- curve_crypto — 94 txs (9.4%)
- lido — 10 txs (1.0%)
- balancer_v1 — 5 txs (0.5%)

## Token settlement / inventory

Top outflow (settlement candidates):
- WETH (48.9%)
- USDC (32.8%)
- USDT (27.8%)
- ERC20(0xA12CC1...49f4f3) (12.9%)
- ERC20(0xe28b3B...ceca30) (7.2%)

Inventory carry between consecutive txs:
- 28.4% of adjacent pairs share a token leg (999 pairs analyzed)
- WETH (18.7% of carries)
- USDT (5.1% of carries)
- USDC (5.0% of carries)
- ERC20(0xA12CC1...49f4f3) (0.8% of carries)
- ERC20(0x2260FA...c2C599) (0.3% of carries)

## Recurring intent sequences (3-tx)

- `AggregatedSwap → AggregatedSwap → AggregatedSwap` × 556 (e.g. 0x80cca5d01e0be7e7a40d392ea24d07ec6c20671438d51c50840689f49a589159)
- `AggregatedSwap → Swap → AggregatedSwap` × 119 (e.g. 0x501a1384177499369dad77f03d1258314de2d72e345afbf4f850bccd6b4b7579)
- `Swap → AggregatedSwap → AggregatedSwap` × 112 (e.g. 0xdc431dc8c593ce5a9555d44a605978e8b048b7821fee62a913616e3335694f7a)
- `AggregatedSwap → AggregatedSwap → Swap` × 109 (e.g. 0x7c5923ba859d4211236ac0e00e3b9f5d129334bc19a5c775f1f7346b219603fb)
- `Swap → AggregatedSwap → Swap` × 24 (e.g. 0x49f938bf05e25f53f605471e2d427f1db549f1ad1d59a79cfe7bebdc427f22a3)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25207135–25207540, 140 txs — Swap (via aggregator) ×140 via uniswap_v3
- Episode 2: blocks 25207557–25207696, 47 txs — Swap (via aggregator) ×47 via uniswap_v3
- Episode 3: blocks 25207709–25208031, 102 txs — Swap (via aggregator) ×102 via weth
- Episode 4: blocks 25208047–25208078, 14 txs — Swap (via aggregator) ×14 via weth
- Episode 5: blocks 25208091–25209065, 353 txs — Swap (via aggregator) ×353 via weth
- Episode 6: blocks 25209084–25209120, 11 txs — Swap (via aggregator) ×11 via weth
- Episode 7: blocks 25209133–25209557, 148 txs — Swap (via aggregator) ×148 via weth
- Episode 8: blocks 25209570–25210073, 185 txs — Swap (via aggregator) ×185 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
