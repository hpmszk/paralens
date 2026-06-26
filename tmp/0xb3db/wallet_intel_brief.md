# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xb3db46971393c86f5b4f435ef177b21e52cd8a0d`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-18 → 2026-06-23 (1000 txs, blocks 0–25378868, ~0.0 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **55%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs
- simpler contract touch sets per tx

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 0.7%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 99.9%
- Median blocks between txs: 34.0
- Unique protocols: 0 | Unique tokens: 1 | Unique actors: 1

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.0%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 0.0%

## Protocol affinity (top)


## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (99.3%)

Inventory carry between consecutive txs:
- 0.0% of adjacent pairs share a token leg (999 pairs analyzed)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 991 (e.g. 0x2b2f89cb5fb8a35d530ad0a30fb577ff30b19c3dcd5e855d265c7d86e49b5c4b)
- `error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset` × 4 (e.g. 0xa565bbedad5f417aab09b39f2edbdc1649be404c4627bb3ab4b432111590b766)
- `error: trace RPC network error: error decoding response body: error decoding response body: request or response body error: error reading a body from connection: connection reset → error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset` × 1 (e.g. 0x93ea62dfd66d49fe7bc0b12644290d44c5a4dad97bf5326f6e3f0bd5b5bdd384)
- `error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → SimpleTransfer → SimpleTransfer` × 1 (e.g. 0x24e17f7c9add7fd4a5773da5108224ddf6bc94884c63ca198f3a3815932da667)
- `error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → error: trace RPC network error: error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): error sending request for url (https://prettiest-withered-flower.ethereum-mainnet.quiknode.pro/ee207d4ad456068080991db742638f1a16ea07f6/): client error (SendRequest): connection error: connection reset → SimpleTransfer` × 1 (e.g. 0x24f24a7ed426a85ae2c661f0d0b985cab578dd975372cf8b563a358a51d6133b)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 0–0, 7 txs — Error ×7 via ?
- Episode 2: blocks 25340769–25340769, 1 txs — Transfer ×1 via ?
- Episode 3: blocks 25340900–25340900, 1 txs — Transfer ×1 via ?
- Episode 4: blocks 25340913–25340913, 1 txs — Transfer ×1 via ?
- Episode 5: blocks 25340936–25340941, 2 txs — Transfer ×2 via ?
- Episode 6: blocks 25340958–25340966, 2 txs — Transfer ×2 via ?
- Episode 7: blocks 25340983–25340994, 2 txs — Transfer ×2 via ?
- Episode 8: blocks 25341054–25341054, 1 txs — Transfer ×1 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
- 7 rows missing resolved dates (block timestamps unavailable).
