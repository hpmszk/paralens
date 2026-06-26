# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xa708daaffa8e54103754736b5514f93847cc9cae`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-08 → 2026-06-17 (83 txs, blocks 25274116–25340287, ~9.2 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **55%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs
- simpler contract touch sets per tx

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 1.2%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 10.5
- Unique protocols: 0 | Unique tokens: 1 | Unique actors: 3

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 77.1%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)


## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (77.1%)

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (82 pairs analyzed)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 52 (e.g. 0x38621119164f6adff4fa4d3e3dc98704c0e8e0deb685c7edc799eec6a8e4a316)
- `NonEconomic → NonEconomic → NonEconomic` × 8 (e.g. 0xbb426e9b398f03fe1ca205fa360256cac89d5adc7f1766db253d84530b178b2e)
- `NonEconomic → SimpleTransfer → SimpleTransfer` × 6 (e.g. 0x74bc0815f5319ea4f59e992a9413face9c202dd705aab3a02c24d7ee6d9fd415)
- `SimpleTransfer → SimpleTransfer → NonEconomic` × 5 (e.g. 0xd056b3de331cb94dfbc53491bdf80eaedea89fc0a7d562df852d555993ae36bd)
- `NonEconomic → NonEconomic → SimpleTransfer` × 4 (e.g. 0x0c9a3467f44c365af0847578a041ef4a5dcb93d79f594370f298ff55dab9421d)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25274116–25274116, 1 txs — Reverted ×1 via ?
- Episode 2: blocks 25275870–25275955, 14 txs — No value movement ×14 via ?
- Episode 3: blocks 25275968–25275998, 5 txs — Transfer ×5 via ?
- Episode 4: blocks 25279734–25279734, 1 txs — No value movement ×1 via ?
- Episode 5: blocks 25279753–25279766, 4 txs — Transfer ×4 via ?
- Episode 6: blocks 25279780–25279780, 1 txs — Transfer ×1 via ?
- Episode 7: blocks 25279981–25279981, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 25279994–25279994, 1 txs — Transfer ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
