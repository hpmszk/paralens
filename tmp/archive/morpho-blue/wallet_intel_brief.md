# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-26 → 2026-07-02 (1000 txs, blocks 25398829–25445596, ~6.5 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **45%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 18.4%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 97.3%
- Median blocks between txs: 20.0
- Unique protocols: 4 | Unique tokens: 44 | Unique actors: 247

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.0%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- morpho_blue — 1000 txs (100.0%)
- weth — 36 txs (3.6%)
- lido — 11 txs (1.1%)
- aave_v3 — 1 txs (0.1%)

## Token settlement / inventory

Top outflow (settlement candidates):
- USDC (20.6%)
- ERC20(0x22aE3D...87d4c7) (2.1%)
- ERC20(0x000000...a9012a) (1.6%)
- USDT (1.4%)
- ERC20(0x2260FA...c2C599) (1.2%)

Inventory carry between consecutive txs:
- 7.2% of adjacent pairs share a token leg (999 pairs analyzed)
- USDC (6.3% of carries)
- ERC20(0x000000...a9012a) (0.2% of carries)
- WETH (0.2% of carries)
- ERC20(0x1aBaEA...1bC33c) (0.1% of carries)
- ERC20(0x2260FA...c2C599) (0.1% of carries)

## Recurring intent sequences (3-tx)

- `LendingWithdraw → LendingWithdraw → LendingWithdraw` × 147 (e.g. 0x378e4b025262ef9b7494b0848e8738d7a444ddf0c147ce98f5fada35e9f5e860)
- `LendingWithdraw → Batch → LendingWithdraw` × 66 (e.g. 0xed0044864628f6d35d558f27e9e0cef0c421895bbf517e27707bff4d81d429e8)
- `LendingWithdraw → LendingWithdraw → Batch` × 54 (e.g. 0x0c8b9e9842e820a3c24947811530a72e0844a6452021e99ccbf342dd6e7236c6)
- `Batch → LendingWithdraw → LendingWithdraw` × 49 (e.g. 0x2ac768be63597c6392a9d71d79971df1b16e7ea90440603b26ca14e4c8493fba)
- `Batch → Batch → Batch` × 47 (e.g. 0xc6163458f65b6d2e43c2a5f9fa6babd6bb94157c2911de55ae012a1c986fdef9)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25398829–25398853, 4 txs — Lending withdraw ×4 via morpho_blue
- Episode 2: blocks 25398909–25398909, 1 txs — Batch / multi-action ×1 via morpho_blue
- Episode 3: blocks 25398935–25398935, 1 txs — Lending withdraw ×1 via morpho_blue
- Episode 4: blocks 25398950–25398950, 1 txs — Lending withdraw ×1 via morpho_blue
- Episode 5: blocks 25399073–25399073, 1 txs — No value movement ×1 via morpho_blue
- Episode 6: blocks 25399275–25399275, 1 txs — Lending withdraw ×1 via morpho_blue
- Episode 7: blocks 25399360–25399360, 1 txs — Batch / multi-action ×1 via morpho_blue
- Episode 8: blocks 25399441–25399441, 1 txs — Lending withdraw ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: $10318029.06574669
- Unrealized: $60.79574371
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
