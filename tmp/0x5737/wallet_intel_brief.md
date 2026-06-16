# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x57372f8a11d98b2c5f242f4da4ae4dd47478b24e`
**Chain:** Ethereum Mainnet
**Window:** 2024-03-31 → 2026-06-16 (3263 txs, blocks 19551732–25330072, ~807.3 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **75%**

Supporting evidence:
- 96.2% txs have actor ≠ signer (controller/executor pattern)
- 100.0% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 8 distinct protocols touched (cross-venue activity)
- 20 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 96.2%
- Actor ≠ signer: 96.2% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 794.5
- Unique protocols: 8 | Unique tokens: 5 | Unique actors: 31

## MEV / automation signals

- Flash loan txs: 0.6%
- Cyclic arbitrage txs: 84.3%
- Cross-pool convergence: 0.0%
- Closed value flow: 51.4%
- Arbitrage-class intents: 89.4%
- Aggregated swap intents: 4.2%

## Protocol affinity (top)

- weth — 3135 txs (96.1%)
- uniswap_v3 — 2803 txs (85.9%)
- uniswap_v2 — 2207 txs (67.6%)
- 1inch — 328 txs (10.1%)
- uniswap_v4 — 43 txs (1.3%)
- lido — 29 txs (0.9%)
- balancer_v2 — 20 txs (0.6%)
- rocket_pool — 17 txs (0.5%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (52.1%)
- WETH (2.1%)
- USDC (0.4%)
- USDT (0.4%)
- ERC20(0xF41190...507255) (0.0%)

Inventory carry between consecutive txs:
- 22.3% of adjacent pairs share a token leg (3262 pairs analyzed)
- ETH (20.1% of carries)
- WETH (1.9% of carries)
- USDT (0.2% of carries)
- USDC (0.1% of carries)

## Recurring intent sequences (3-tx)

- `Arbitrage → Arbitrage → Arbitrage` × 2518 (e.g. 0x1ebab943da857b4a21a214e805399a2e49db97e23de4188d86a390a029e2d582)
- `Arbitrage → Arbitrage → SimpleTransfer` × 66 (e.g. 0x278c71fdd43146b2803afff2686992b70f88394402dcb54a79645e0b2769c1e4)
- `SimpleTransfer → Arbitrage → Arbitrage` × 64 (e.g. 0x84ad55abf9c24669c32ce46d223090efc448f4dbd17e349fcf58dc838c3a736d)
- `Arbitrage → SimpleTransfer → Arbitrage` × 60 (e.g. 0x56469b37b1415b7b701ced623c2c14d3c602df4db38fa8e912b30d3147dbccbf)
- `AggregatedSwap → Arbitrage → Arbitrage` × 54 (e.g. 0xaf622927939a0644d81fb1b09671c7859eed2b49930f9e9b44d0e618a0cc3c7d)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 19551732–19551732, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 19605625–19605625, 1 txs — Transfer ×1 via ?
- Episode 3: blocks 19607465–19607465, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 19608141–19608141, 1 txs — Transfer ×1 via ?
- Episode 5: blocks 19608330–19608330, 1 txs — Transfer ×1 via ?
- Episode 6: blocks 19608650–19608650, 1 txs — Transfer ×1 via ?
- Episode 7: blocks 19608847–19608847, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 19608882–19608882, 1 txs — Transfer ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $-5.6723053
- Unrealized: $-12781.97887882
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
