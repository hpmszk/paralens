# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x7aea80c81d574301ceb5b828a45453d027f06546`
**Chain:** Ethereum Mainnet
**Window:** 2025-10-14 → 2026-06-12 (77 txs, blocks 23576719–25302363, ~241.0 days)

## Primary hypothesis (engine-derived)

**Aggregator-routed swapper / routing bot** — confidence **35%**

Supporting evidence:
- 3 distinct routers used
- 9 protocols (multi-venue routing)

## Cross-transaction KPIs

- Classified: 97.4% | Flagged: 51.9%
- Actor ≠ signer: 49.4% | Exactly 1 tx/block: 14.3%
- Median blocks between txs: 390.0
- Unique protocols: 9 | Unique tokens: 4 | Unique actors: 11

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 5.2%
- Cross-pool convergence: 0.0%
- Closed value flow: 10.4%
- Arbitrage-class intents: 6.5%
- Aggregated swap intents: 20.8%

## Protocol affinity (top)

- uniswap_v4 — 24 txs (31.2%)
- weth — 19 txs (24.7%)
- uniswap_v3 — 16 txs (20.8%)
- permit2 — 11 txs (14.3%)
- uniswap_universal_router — 9 txs (11.7%)
- 1inch — 8 txs (10.4%)
- curve — 5 txs (6.5%)
- across — 1 txs (1.3%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (19.5%)
- ERC20(0xc8Fb80...888888) (16.9%)
- USDC (9.1%)
- ERC20(0xaaeE1A...C21C7a) (5.2%)

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (76 pairs analyzed)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → AggregatedSwap → ApprovalOnly` × 10 (e.g. 0x166f9b481416234d363b7463b8219e429923ee2e6bcc6fe2c3eb8ea711c96e90)
- `ApprovalOnly → SimpleTransfer → AggregatedSwap` × 8 (e.g. 0xe0556827d67ba40616c252b08ebb2279576def9b87a2eda5d8892589a7f130e2)
- `AggregatedSwap → ApprovalOnly → SimpleTransfer` × 7 (e.g. 0xe8e707fbd6d86d92a037a2d80ada06d4d5a4175e1fbb13a70c6ac93495c04ac4)
- `ApprovalOnly → AggregatedSwap → ApprovalOnly` × 6 (e.g. 0x0bda85cb7c8ef58254bc9ffd814d23dd887661b1a75c111c93162f632d1bc114)
- `ApprovalOnly → Arbitrage → ApprovalOnly` × 5 (e.g. 0xb609b990661d439e0b7e1ad98d2cbe6f81f96aae9ad6d8e09cddfd62519d7f68)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 23576719–23576719, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 25128612–25128612, 2 txs — Swap (via aggregator) ×2 via weth
- Episode 3: blocks 25129900–25129900, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 25136902–25136902, 2 txs — Unclassified ×2 via ?
- Episode 5: blocks 25225093–25225093, 2 txs — Swap (cyclic) ×2 via weth
- Episode 6: blocks 25227623–25227623, 2 txs — Arbitrage ×2 via uniswap_v4
- Episode 7: blocks 25228262–25228268, 4 txs — Swap (via aggregator) ×4 via uniswap_v4
- Episode 8: blocks 25228887–25228891, 4 txs — Approval only ×4 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: $2196.54830424
- Unrealized: $-24.24332037
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
