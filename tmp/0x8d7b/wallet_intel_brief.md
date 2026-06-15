# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x8d7b8b84c1c11e123590ec13cf7b0db2be89b866`
**Chain:** Ethereum Mainnet
**Window:** 2026-04-23 → 2026-06-11 (1000 txs, blocks 24945312–25291221, ~48.2 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **75%**

Supporting evidence:
- 99.9% txs have actor ≠ signer (controller/executor pattern)
- 100.0% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 9 distinct protocols touched (cross-venue activity)
- 35 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 99.9%
- Actor ≠ signer: 99.9% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 193.0
- Unique protocols: 9 | Unique tokens: 2 | Unique actors: 2

## MEV / automation signals

- Flash loan txs: 0.3%
- Cyclic arbitrage txs: 57.9%
- Cross-pool convergence: 0.0%
- Closed value flow: 21.9%
- Arbitrage-class intents: 93.8%
- Aggregated swap intents: 5.7%

## Protocol affinity (top)

- weth — 999 txs (99.9%)
- uniswap_v3 — 804 txs (80.4%)
- uniswap_v2 — 609 txs (60.9%)
- 1inch — 487 txs (48.7%)
- lido — 6 txs (0.6%)
- permit2 — 5 txs (0.5%)
- balancer_v2 — 3 txs (0.3%)
- rocket_pool — 3 txs (0.3%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (17.1%)
- WETH (0.4%)

Inventory carry between consecutive txs:
- 12.5% of adjacent pairs share a token leg (999 pairs analyzed)
- ETH (12.1% of carries)
- WETH (0.4% of carries)

## Recurring intent sequences (3-tx)

- `Arbitrage → Arbitrage → Arbitrage` × 838 (e.g. 0xff66636b10f078431b2520bc3a62717633eb34b4feb1b7b40425738f930f34ab)
- `Arbitrage → Arbitrage → AggregatedSwap` × 43 (e.g. 0x1c467e142d6b56bbcf431913e5aaab27ab30f0ab2b0c65bde87b95e29df43820)
- `AggregatedSwap → Arbitrage → Arbitrage` × 42 (e.g. 0x84a38a3c83e357c8f72146a2e5ba6ae4d5874067bcb66d5b1430c321886128d0)
- `Arbitrage → AggregatedSwap → Arbitrage` × 36 (e.g. 0x0cc064fcefc0fbf6e64cbd9264f9c6d75481283b87cf12678e4c565cd8786464)
- `AggregatedSwap → AggregatedSwap → Arbitrage` × 10 (e.g. 0x3b2e702c30e44c1e159b7ac65d81a1b941ca1053391e0c9e818c54b82c016b2a)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 24945312–24945312, 1 txs — Arbitrage ×1 via weth
- Episode 2: blocks 24945626–24945626, 1 txs — Arbitrage ×1 via weth
- Episode 3: blocks 24946013–24946013, 1 txs — Arbitrage ×1 via weth
- Episode 4: blocks 24946172–24946172, 1 txs — Arbitrage ×1 via weth
- Episode 5: blocks 24946584–24946584, 1 txs — Arbitrage ×1 via weth
- Episode 6: blocks 24946658–24946671, 3 txs — Arbitrage ×3 via weth
- Episode 7: blocks 24946809–24946809, 1 txs — Arbitrage ×1 via weth
- Episode 8: blocks 24947264–24947264, 1 txs — Arbitrage ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
