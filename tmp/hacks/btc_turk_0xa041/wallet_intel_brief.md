# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xa041feb3a8297c5689fee180083164a061a17fd6`
**Chain:** Ethereum Mainnet
**Window:** 2025-08-14 → 2025-08-31 (404 txs, blocks 23138869–23257733, ~16.6 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **50%** NOTE ON HUMAN : This wallet is flagged as BTC turk hacker 1

Supporting evidence:
- 74.8% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 15 distinct protocols touched (cross-venue activity)
- 27 burst clusters (≥3 txs / 50 blocks)

Contradicting / ambiguous evidence:
- low arbitrage / aggregated-swap intent rate

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 26.5%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 74.8%
- Median blocks between txs: 4.0
- Unique protocols: 15 | Unique tokens: 79 | Unique actors: 10

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 1.2%
- Cross-pool convergence: 0.0%
- Closed value flow: 4.2%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 18.6%

## Protocol affinity (top)

- weth — 92 txs (22.8%)
- uniswap_v3 — 66 txs (16.3%)
- safe — 61 txs (15.1%)
- uniswap_v2 — 43 txs (10.6%)
- permit2 — 39 txs (9.7%)
- uniswap_v4 — 35 txs (8.7%)
- uniswap_universal_router — 10 txs (2.5%)
- curve — 5 txs (1.2%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (51.0%)
- ERC20(0x00c83a...01a7A7) (1.0%)
- ERC20(0x3c3a81...6bf354) (1.0%)
- ERC20(0x698588...3271cd) (1.0%)
- ERC20(0xF57e7e...6e79fF) (1.0%)

Inventory carry between consecutive txs:
- 16.1% of adjacent pairs share a token leg (403 pairs analyzed)
- ETH (16.1% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 95 (e.g. 0xf8d6ac345df9f5034e459e8eaa3fdac9fc3f4eae6eba26ba48dee69c90aa4cda)
- `AggregatedSwap → ApprovalOnly → SimpleTransfer` × 54 (e.g. 0xa85ef9e9f7c3157bb73240a66096ef7eb2279d07ab8815a5ed3934b9cd6a58ec)
- `SimpleTransfer → AggregatedSwap → ApprovalOnly` × 54 (e.g. 0xd9f3f905a6ecd68f202da05b1cdc62af934064e02387f0229948aefd8fbebb67)
- `ApprovalOnly → SimpleTransfer → AggregatedSwap` × 46 (e.g. 0x5b63d3e898848f58b46bb39658cf058183f278734f85f89d8b79ab314f9925a1)
- `ApprovalOnly → SimpleTransfer → SimpleTransfer` × 20 (e.g. 0x87d3f4f156ca237353b6cc86c80351b3c197be561be1e6f448b1909476c0d33b)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 23138869–23138876, 2 txs — Transfer ×2 via ?
- Episode 2: blocks 23138903–23138903, 1 txs — Transfer ×1 via ?
- Episode 3: blocks 23138988–23138988, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 23139017–23139032, 3 txs — Approval only ×3 via weth
- Episode 5: blocks 23139146–23139268, 20 txs — Approval only ×20 via weth
- Episode 6: blocks 23139281–23139287, 3 txs — Transfer ×3 via ?
- Episode 7: blocks 23139302–23139302, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 23139334–23139342, 2 txs — Approval only ×2 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $3556726.44242934
- Unrealized: $-0.00753269
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
