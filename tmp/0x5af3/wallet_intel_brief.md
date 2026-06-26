# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x5af38735b215b00aa7c9f93fed7ee415cecb36e1`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-08 → 2026-06-23 (118 txs, blocks 25275762–25379876, ~14.5 days)

## Primary hypothesis (engine-derived)

**Exploit / Funds Movement (flagged)** — confidence **70%**

Supporting evidence:
- publicly flagged: JaredFromSubway Exploiter (funded sibling) (Exploit / Drainer; via Etherscan name tag (funded by Exploiter 1))

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 0.8%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 18.0
- Unique protocols: 1 | Unique tokens: 1 | Unique actors: 19

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 59.3%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)

- weth — 1 txs (0.8%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (80.5%)

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (117 pairs analyzed)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 78 (e.g. 0x9a62afbd1a07dd2ed57efbfe73632801797ce5b86fad17c3b1018e1a4ab81300)
- `NonEconomic → NonEconomic → NonEconomic` × 7 (e.g. 0xcff6cec97ee7b206a5f9fc4ee224e8ec3854fa31040a0ea9432f0a206df4a680)
- `NonEconomic → SimpleTransfer → SimpleTransfer` × 7 (e.g. 0x79f8f9c74d58714a068ef0eb03686685bd4ad84e7a659f003532c29714630f6d)
- `SimpleTransfer → SimpleTransfer → NonEconomic` × 7 (e.g. 0xbf28d75a4c62ba527a98cf9ac5988931aa21a8b459591914cb32a3fc7b71c484)
- `SimpleTransfer → NonEconomic → NonEconomic` × 6 (e.g. 0xb2ed82dbf95a537f84418d1f712ebe3f79de39c2ebc5b6906405857a3591fecb)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25275762–25275762, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 25275932–25275955, 3 txs — No value movement ×3 via ?
- Episode 3: blocks 25275968–25275998, 5 txs — Transfer ×5 via ?
- Episode 4: blocks 25279046–25279046, 1 txs — No value movement ×1 via ?
- Episode 5: blocks 25279638–25279638, 1 txs — Transfer ×1 via ?
- Episode 6: blocks 25279680–25279680, 1 txs — Transfer ×1 via ?
- Episode 7: blocks 25279698–25279698, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 25279734–25279734, 1 txs — No value movement ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $31.88010107
- Unrealized: $-251.74806554
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
