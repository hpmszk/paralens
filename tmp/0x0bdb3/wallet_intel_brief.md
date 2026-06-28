# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-27 → 2026-06-27 (1000 txs, blocks 25408363–25409623, ~0.2 days)

## Primary hypothesis (engine-derived)

**Aggregator-routed swapper / routing bot** — confidence **70%**

Supporting evidence:
- 50.1% AggregatedSwap intents
- 2 distinct routers used
- 8 protocols (multi-venue routing)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 99.5%
- Actor ≠ signer: 99.5% | Exactly 1 tx/block: 52.9%
- Median blocks between txs: 2.0
- Unique protocols: 8 | Unique tokens: 119 | Unique actors: 2

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.1%
- Closed value flow: 53.6%
- Arbitrage-class intents: 0.4%
- Aggregated swap intents: 50.1%

## Protocol affinity (top)

- weth — 948 txs (94.8%)
- uniswap_v3 — 576 txs (57.6%)
- uniswap_v4 — 445 txs (44.5%)
- uniswap_v2 — 263 txs (26.3%)
- balancer_v1 — 78 txs (7.8%)
- curve — 56 txs (5.6%)
- curve_crypto — 55 txs (5.5%)
- lido — 4 txs (0.4%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (45.4%)
- WETH (33.9%)
- USDC (31.7%)
- USDT (27.5%)
- ERC20(0x7Fc665...2DDaE9) (12.1%)

Inventory carry between consecutive txs:
- 34.4% of adjacent pairs share a token leg (999 pairs analyzed)
- ETH (19.3% of carries)
- WETH (13.0% of carries)
- USDC (3.0% of carries)
- USDT (1.7% of carries)
- ERC20(0x7Fc665...2DDaE9) (0.5% of carries)

## Recurring intent sequences (3-tx)

- `AggregatedSwap → Swap → AggregatedSwap` × 151 (e.g. 0x0a1b2f7767ead0a6ea8b8f24105386c640a3f8e481e5d53a19ca3cbd02f5966a)
- `Swap → AggregatedSwap → Swap` × 127 (e.g. 0xe5bb625ab8e9fecb20a156cf5cb33ee0731132d4b659e21e6634362c62ebe3e4)
- `Swap → AggregatedSwap → AggregatedSwap` × 124 (e.g. 0xd50b8e68d68b2193a6c8aac2b48f7ecede347c73a22d810582ed7ccb16e84413)
- `AggregatedSwap → AggregatedSwap → Swap` × 123 (e.g. 0xe66822c24c753b4ede2385b6a1e500811250d2ff1c4e4a521873dbcca0bb52c3)
- `Swap → Swap → Swap` × 108 (e.g. 0xa50605d095b11731e8203263589af70bf4c40fc91ef07841a769a4f66e89c8c4)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25408363–25409623, 1000 txs — Swap (via aggregator) ×1000 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: $906213.71832982
- Unrealized: $2707.00683565
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
