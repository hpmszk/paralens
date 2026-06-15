# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x4094adfab3366ff9b2a28b69e691e93d73b5e64b`
**Chain:** Ethereum Mainnet
**Window:** 2021-06-17 → 2026-06-05 (1321 txs, blocks 12649302–25253211, ~1814.7 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **50%**

Supporting evidence:
- 99.2% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 15 distinct protocols touched (cross-venue activity)
- 187 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 99.9% | Flagged: 58.3%
- Actor ≠ signer: 41.6% | Exactly 1 tx/block: 99.2%
- Median blocks between txs: 14.0
- Unique protocols: 15 | Unique tokens: 78 | Unique actors: 128

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 2.6%
- Cross-pool convergence: 0.0%
- Closed value flow: 3.9%
- Arbitrage-class intents: 5.1%
- Aggregated swap intents: 4.3%

## Protocol affinity (top)

- aave_v3 — 407 txs (30.8%)
- weth — 263 txs (19.9%)
- uniswap_v2 — 183 txs (13.9%)
- uniswap_v3 — 143 txs (10.8%)
- lido — 65 txs (4.9%)
- uniswap_universal_router — 40 txs (3.0%)
- 0x — 39 txs (3.0%)
- curve — 39 txs (3.0%)

## Token settlement / inventory

Top outflow (settlement candidates):
- USDC (12.3%)
- ERC20(0x514910...F986CA) (5.5%)
- ETH (4.8%)
- ERC20(0x98C23E...e16F5c) (4.4%)
- ERC20(0x5E8C8A...e7E51a) (4.3%)

Inventory carry between consecutive txs:
- 5.2% of adjacent pairs share a token leg (1320 pairs analyzed)
- USDC (2.8% of carries)
- ERC20(0x514910...F986CA) (0.8% of carries)
- ETH (0.5% of carries)
- ERC20(0xD533a9...34cd52) (0.4% of carries)
- ERC20(0x98C23E...e16F5c) (0.2% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → Borrow → SimpleTransfer` × 34 (e.g. 0x8720f289d03f169ebf309aca11231743439a21e497b9d50d18c701746faf70ce)
- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 31 (e.g. 0x96a5a22cd844391403a41ce757225f266b88ca7d369d0ca7f80720e6c34d54c7)
- `LendingWithdraw → LendingDeposit → LendingWithdraw` × 25 (e.g. 0x11027d5693c9913bb1dd034e285dad4d8622698b19a7c4f9193b427b8ba6ffed)
- `Borrow → SimpleTransfer → Borrow` × 24 (e.g. 0xd8b46ec3eea1164c0b67ada8a731d17e4cbe2da8bac9e0ae077bdbc0dc22bc97)
- `LendingDeposit → LendingWithdraw → LendingDeposit` × 22 (e.g. 0x18883f05a81ca8932cb1db025b0b66f226359ed0bf4b1431664ae98de8503739)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 12649302–12649302, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 12649446–12649446, 1 txs — Approval only ×1 via ?
- Episode 3: blocks 12649486–12649501, 3 txs — Batch transfer ×3 via weth
- Episode 4: blocks 12649515–12649518, 2 txs — Batch transfer ×2 via weth
- Episode 5: blocks 12649632–12649638, 2 txs — Batch transfer ×2 via weth
- Episode 6: blocks 12652260–12652260, 1 txs — Lending withdraw ×1 via compound_v3
- Episode 7: blocks 12652330–12652330, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 12652363–12652363, 1 txs — Batch transfer ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $39449.2014421
- Unrealized: $-15312.14020649
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
