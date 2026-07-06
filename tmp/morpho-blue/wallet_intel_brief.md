# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb`
**Chain:** Ethereum Mainnet
**Window:** 2024-05-01 → 2026-07-04 (74225 txs, blocks 18883125–25459419, ~0.0 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **45%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 43.2%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 94.2%
- Median blocks between txs: 14.0
- Unique protocols: 6 | Unique tokens: 353 | Unique actors: 5729

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.0%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- morpho_blue — 74225 txs (100.0%)
- weth — 2161 txs (2.9%)
- lido — 1108 txs (1.5%)
- aave_v3 — 30 txs (0.0%)
- metamorpho — 13 txs (0.0%)
- rocket_pool — 6 txs (0.0%)

## Token settlement / inventory

Top outflow (settlement candidates):
- USDC (12.7%)
- ERC20(0xdC035D...07384F) (9.4%)
- ERC20(0xaaeE1A...C21C7a) (2.9%)
- ERC20(0x76e222...2B49A8) (1.9%)
- ERC20(0xE0f63A...b2c56C) (1.9%)

Inventory carry between consecutive txs:
- 7.2% of adjacent pairs share a token leg (74224 pairs analyzed)
- USDC (5.5% of carries)
- ERC20(0xdC035D...07384F) (1.0% of carries)
- ERC20(0xaaeE1A...C21C7a) (0.1% of carries)
- WETH (0.1% of carries)
- ERC20(0x05BE1d...829A60) (0.1% of carries)

## Recurring intent sequences (3-tx)

- `LendingWithdraw → LendingWithdraw → LendingWithdraw` × 5046 (e.g. 0xef996c0dfb5b43f0fffac1b7459d39b0a614372432b1ebd86c4953b7f2756e68)
- `LendingDeposit → LendingDeposit → LendingDeposit` × 3864 (e.g. 0x7f6a95010eac59cf7200506c86a720d80841ffcb48378aac46331c9791924986)
- `LendingWithdraw → LendingDeposit → LendingWithdraw` × 3806 (e.g. 0xd402bb9644a241921f0066f66099fd7380060a699624c9f4eee3b8055fd6717f)
- `LendingDeposit → LendingWithdraw → LendingDeposit` × 3527 (e.g. 0x8f44dd954496786a3fdb9ed25e6f4fd800afdddf1116ce28250ec25b9b259ace)
- `LendingDeposit → Borrow → LendingDeposit` × 2938 (e.g. 0x72ea387606c94feaba443fa10728dbfd247048602b58567269cbb782ed4265d2)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 18883125–18883134, 10 txs — No value movement ×10 via morpho_blue
- Episode 2: blocks 18883195–18883195, 1 txs — No value movement ×1 via morpho_blue
- Episode 3: blocks 18919623–18919623, 1 txs — No value movement ×1 via morpho_blue
- Episode 4: blocks 18919858–18919860, 2 txs — No value movement ×2 via morpho_blue
- Episode 5: blocks 18925864–18925864, 1 txs — No value movement ×1 via morpho_blue
- Episode 6: blocks 18925910–18925910, 1 txs — No value movement ×1 via morpho_blue
- Episode 7: blocks 18975170–18975170, 1 txs — No value movement ×1 via morpho_blue
- Episode 8: blocks 18982364–18982364, 1 txs — No value movement ×1 via morpho_blue

## Portfolio PnL (FIFO, bounded window)

- Realized: $371640507.04950097
- Unrealized: $-19464434.77786911
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
- 428 rows missing resolved dates (block timestamps unavailable).
