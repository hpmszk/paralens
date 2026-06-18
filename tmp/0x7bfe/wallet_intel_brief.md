# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x7bfee91193d9df2ac0bfe90191d40f23c773c060`
**Chain:** Ethereum Mainnet
**Window:** 2025-07-23 → 2026-06-16 (1000 txs, blocks 22978625–25331186, ~328.6 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **50%**

Supporting evidence:
- 99.9% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 20 distinct protocols touched (cross-venue activity)
- 144 burst clusters (≥3 txs / 50 blocks)

Contradicting / ambiguous evidence:
- low arbitrage / aggregated-swap intent rate

## Cross-transaction KPIs

- Classified: 99.1% | Flagged: 63.6%
- Actor ≠ signer: 13.3% | Exactly 1 tx/block: 99.9%
- Median blocks between txs: 6.0
- Unique protocols: 22 | Unique tokens: 176 | Unique actors: 98

## MEV / automation signals

- Flash loan txs: 0.1%
- Cyclic arbitrage txs: 1.5%
- Cross-pool convergence: 0.0%
- Closed value flow: 8.6%
- Arbitrage-class intents: 1.9%
- Aggregated swap intents: 12.2%

## Protocol affinity (top)

- weth — 157 txs (15.7%)
- lido — 116 txs (11.6%)
- aave_v3 — 111 txs (11.1%)
- uniswap_v3 — 81 txs (8.1%)
- 1inch — 60 txs (6.0%)
- uniswap_v4 — 49 txs (4.9%)
- curve — 47 txs (4.7%)
- permit2 — 33 txs (3.3%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (9.3%)
- USDC (7.9%)
- USDT (2.9%)
- ERC20(0x7f39C5...5E2Ca0) (1.9%)
- ERC20(0x6df1C1...2f45A8) (1.6%)

Inventory carry between consecutive txs:
- 1.9% of adjacent pairs share a token leg (999 pairs analyzed)
- USDC (1.2% of carries)
- ETH (0.2% of carries)
- USDT (0.2% of carries)
- ERC20(0x4e3FBD...5B9D2B) (0.1% of carries)
- ERC20(0x7f39C5...5E2Ca0) (0.1% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 62 (e.g. 0x6c825d26f2c45b2a3e94f23478ff9819d270193bd0d2d587f7a6857ab0afe66e)
- `ApprovalOnly → ApprovalOnly → ApprovalOnly` × 34 (e.g. 0x9dcfcbc2526e02283a0aeab39683061fc6161e89a56d8fffb1a54a6acd572109)
- `ApprovalOnly → AggregatedSwap → ApprovalOnly` × 15 (e.g. 0x68118a4e430379e0e1a93877bfc988061fc8e224ca65b804266cf3a76a9cca27)
- `ApprovalOnly → SimpleTransfer → ApprovalOnly` × 14 (e.g. 0x585d9dcb7094022461efff478d9b474987d569daefffbf341f7ce2ac3d8508b6)
- `ApprovalOnly → ApprovalOnly → AggregatedSwap` × 13 (e.g. 0x51577326332ca841297e7cc06fcfa0226bea6a664388a5bb3331abda33133e52)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 22978625–22978625, 1 txs — Swap ×1 via uniswap_v3
- Episode 2: blocks 22978644–22978664, 8 txs — Approval only ×8 via lido
- Episode 3: blocks 22978683–22978683, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 22978706–22978719, 3 txs — Transfer ×3 via ?
- Episode 5: blocks 22978784–22978784, 1 txs — Transfer ×1 via ?
- Episode 6: blocks 22983083–22983083, 1 txs — Transfer ×1 via ?
- Episode 7: blocks 22983931–22983931, 1 txs — Approval only ×1 via ?
- Episode 8: blocks 22983947–22983954, 3 txs — Approval only ×3 via aave_v3

## Portfolio PnL (FIFO, bounded window)

- Realized: $6364016.6740012
- Unrealized: $-185819.27857656
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
