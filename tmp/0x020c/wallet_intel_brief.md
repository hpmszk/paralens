# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x020ca66c30bec2c4fe3861a94e4db4a498a35872`
**Chain:** Ethereum Mainnet
**Window:** 2024-11-18 → 2026-06-23 (1000 txs, blocks 21216269–25380910, ~581.9 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **55%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs
- simpler contract touch sets per tx

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 34.0%
- Actor ≠ signer: 3.8% | Exactly 1 tx/block: 97.6%
- Median blocks between txs: 43.0
- Unique protocols: 17 | Unique tokens: 113 | Unique actors: 60

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.5%
- Cross-pool convergence: 0.0%
- Closed value flow: 14.9%
- Arbitrage-class intents: 0.1%
- Aggregated swap intents: 10.8%

## Protocol affinity (top)

- weth — 155 txs (15.5%)
- uniswap_v4 — 96 txs (9.6%)
- uniswap_universal_router — 89 txs (8.9%)
- uniswap_v3 — 59 txs (5.9%)
- seaport — 43 txs (4.3%)
- permit2 — 22 txs (2.2%)
- uniswap_v2 — 20 txs (2.0%)
- cctp_v2 — 18 txs (1.8%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (37.6%)
- USDC (16.3%)
- WETH (2.3%)
- DAI (1.6%)
- USDT (1.6%)

Inventory carry between consecutive txs:
- 1.0% of adjacent pairs share a token leg (999 pairs analyzed)
- ERC20(0xE957ea...308E29) (0.3% of carries)
- ETH (0.3% of carries)
- USDC (0.2% of carries)
- ERC20(0xa0ED33...641909) (0.1% of carries)
- WETH (0.1% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 184 (e.g. 0x76886af983c343bf477d1d4d30bba33a31c3c0baab3165b43c1e87276389fa21)
- `ApprovalOnly → ApprovalOnly → ApprovalOnly` × 82 (e.g. 0x8906e9f2aff653fd8de90995fdf4142c567d8415a420aca9c16263d1e8cc4d07)
- `NonEconomic → NonEconomic → NonEconomic` × 53 (e.g. 0xb8118a6279d7cdd25698f90a0c84c60749b376954ac94febe746abec2d6b771b)
- `ApprovalOnly → SimpleTransfer → ApprovalOnly` × 32 (e.g. 0xf3d5e4f7b0a6d3bd274ec196507a25cf6778504cd282cb616684e2b3223cb62f)
- `SimpleTransfer → ApprovalOnly → SimpleTransfer` × 30 (e.g. 0xbfcc23b62ea30ae2fab835b54aa07a1727aa960dfa90729fd8af38591a8e2b8c)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 21216269–21216269, 1 txs — NFT purchase ×1 via safe
- Episode 2: blocks 21217345–21217345, 1 txs — Transfer ×1 via ?
- Episode 3: blocks 21220294–21220294, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 21223809–21223809, 1 txs — Transfer ×1 via ?
- Episode 5: blocks 21223936–21223941, 2 txs — NFT purchase ×2 via ?
- Episode 6: blocks 21223962–21223962, 1 txs — Swap (via aggregator) ×1 via weth
- Episode 7: blocks 21224520–21224525, 2 txs — LP add ×2 via weth
- Episode 8: blocks 21235808–21235808, 1 txs — Transfer ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $2857898.89916967
- Unrealized: $-254022.45628792
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
