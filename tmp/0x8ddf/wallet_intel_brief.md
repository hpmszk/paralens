# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x8ddfa84bbf59c0e6dbd05a56e9b9931b64255f08`
**Chain:** Ethereum Mainnet
**Window:** 2022-12-07 → 2026-06-29 (22 txs, blocks 16131661–25423645, ~1300.2 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **55%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs
- simpler contract touch sets per tx

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 22.7%
- Actor ≠ signer: 9.1% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 20298.0
- Unique protocols: 2 | Unique tokens: 6 | Unique actors: 7

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 4.5%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- safe — 1 txs (4.5%)
- uniswap_v2 — 1 txs (4.5%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (59.1%)
- DAI (4.5%)
- ERC20(0x455e53...FFC3F6) (4.5%)
- ERC20(0x8eea6c...1f75F4) (4.5%)
- NFT(0x86358F...2d8b60 #6289438987799705620193576295010965645851571) (4.5%)

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (21 pairs analyzed)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 9 (e.g. 0xec4ca31a082c921062c8e8595d497d0e9d6030ba199f5f34031a798338634f2a)
- `ApprovalOnly → SimpleTransfer → SimpleTransfer` × 1 (e.g. 0xe3646daf5e2522c0d80bc9a0750005b2e1d53051e44f47497561246e64035fac)
- `BatchTransfer → SimpleTransfer → SimpleTransfer` × 1 (e.g. 0xa072c23160e8473207a24e96ef0fcd5378a4bb84a6146262bfd121b859e1d905)
- `LiquidityProvision → NftPurchase → BatchTransfer` × 1 (e.g. 0x1154f11d43dc52ed9d524acad207d8043df97aa5e532a92d52e657b6a3241181)
- `NftPurchase → BatchTransfer → SimpleTransfer` × 1 (e.g. 0x693391f41e54757c8704e1c0b4d200a2f285a7eb9769a3f2231390d73dea0c87)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 16131661–16131661, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 16141383–16141383, 1 txs — No value movement ×1 via ?
- Episode 3: blocks 16143821–16143821, 1 txs — No value movement ×1 via ?
- Episode 4: blocks 16368143–16368143, 1 txs — Transfer ×1 via ?
- Episode 5: blocks 18786379–18786379, 1 txs — Transfer ×1 via ?
- Episode 6: blocks 19466051–19466054, 2 txs — Transfer ×2 via ?
- Episode 7: blocks 19466075–19466075, 1 txs — LP add ×1 via uniswap_v2
- Episode 8: blocks 21881903–21881903, 1 txs — NFT purchase ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $46240.87945525
- Unrealized: $-339.20162773
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
