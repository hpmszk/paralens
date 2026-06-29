# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x629ec4737cc3197dad07ece6001b31cddc776f43`
**Chain:** Ethereum Mainnet
**Window:** ? → ? (398 txs, blocks 13730944–23727714, ~0.0 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **50%**

Supporting evidence:
- 100.0% of active blocks have exactly one tx (bot cadence)
- structural arb motifs (cyclic/closed flow) present
- 11 distinct protocols touched (cross-venue activity)
- 43 burst clusters (≥3 txs / 50 blocks)

Contradicting / ambiguous evidence:
- low arbitrage / aggregated-swap intent rate

## Cross-transaction KPIs

- Classified: 99.7% | Flagged: 76.1%
- Actor ≠ signer: 1.5% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 51.0
- Unique protocols: 11 | Unique tokens: 107 | Unique actors: 6

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 6.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 7.3%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 11.1%

## Protocol affinity (top)

- weth — 138 txs (34.7%)
- uniswap_v2 — 75 txs (18.8%)
- 0x — 58 txs (14.6%)
- uniswap_v3 — 55 txs (13.8%)
- 1inch — 25 txs (6.3%)
- seaport — 19 txs (4.8%)
- permit2 — 8 txs (2.0%)
- cow — 7 txs (1.8%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (33.4%)
- USDC (23.6%)
- ERC20(0xaaeE1A...C21C7a) (10.8%)
- ERC20(0xD101dC...07F571) (1.5%)
- WETH (1.5%)

Inventory carry between consecutive txs:
- 6.8% of adjacent pairs share a token leg (397 pairs analyzed)
- USDC (6.5% of carries)
- ETH (0.3% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 34 (e.g. 0x624b9fe6df2fa1b7e0a9e0c0b848d9228ee6c62e39edc1042acf192158aabb4f)
- `SimpleTransfer → ApprovalOnly → SimpleTransfer` × 20 (e.g. 0xecacc072e1d954d32bd175d680dc84bbd3b55983f73a6ec94ebabfc7500037fc)
- `ApprovalOnly → SimpleTransfer → ApprovalOnly` × 17 (e.g. 0x9f350b0999ca5f462a4da33418cc0649fea8c6c3ec72148c7102724f841ec2db)
- `SimpleTransfer → AggregatedSwap → SimpleTransfer` × 17 (e.g. 0x6277beea27ade0b0c49fdc55fa4870c5acb760865d56804651b4586752034b1e)
- `Swap → Swap → Swap` × 16 (e.g. 0xc93e5b6b388cd47a5dc2b9102391d0cb9de5c6ae9c694df0fea2ca65097e7dc7)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 13730944–13730944, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 13800999–13800999, 1 txs — Transfer ×1 via ?
- Episode 3: blocks 13804987–13804987, 1 txs — NFT purchase ×1 via ?
- Episode 4: blocks 14225085–14225094, 2 txs — Contract deployment ×2 via ?
- Episode 5: blocks 14296423–14296423, 1 txs — Transfer ×1 via ?
- Episode 6: blocks 14445478–14445478, 1 txs — NFT purchase ×1 via ?
- Episode 7: blocks 14445602–14445602, 1 txs — Approval only ×1 via ?
- Episode 8: blocks 14446487–14446487, 1 txs — No value movement ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $13999.337726
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
- 398 rows missing resolved dates (block timestamps unavailable).
