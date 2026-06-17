# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xe3431e7a6ac7c814286f69592bf8605bf21d9d82`
**Chain:** Ethereum Mainnet
**Window:** 2019-03-10 → 2026-06-17 (677 txs, blocks 7343031–25334520, ~2655.4 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **55%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs
- simpler contract touch sets per tx

## Cross-transaction KPIs

- Classified: 93.8% | Flagged: 27.9%
- Actor ≠ signer: 7.1% | Exactly 1 tx/block: 95.6%
- Median blocks between txs: 42.0
- Unique protocols: 17 | Unique tokens: 42 | Unique actors: 70

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.6%
- Cross-pool convergence: 0.0%
- Closed value flow: 9.9%
- Arbitrage-class intents: 0.7%
- Aggregated swap intents: 2.5%

## Protocol affinity (top)

- weth — 92 txs (13.6%)
- uniswap_v2 — 30 txs (4.4%)
- safe — 23 txs (3.4%)
- uniswap_v3 — 19 txs (2.8%)
- maker — 17 txs (2.5%)
- 1inch — 12 txs (1.8%)
- aave_v3 — 12 txs (1.8%)
- rocket_pool — 12 txs (1.8%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (43.1%)
- USDC (9.9%)
- DAI (2.5%)
- ERC20(0xd7c49C...D4Cf3B) (1.3%)
- ERC20(0x2260FA...c2C599) (0.7%)

Inventory carry between consecutive txs:
- 3.0% of adjacent pairs share a token leg (676 pairs analyzed)
- ETH (2.7% of carries)
- USDC (0.3% of carries)

## Recurring intent sequences (3-tx)

- `SimpleTransfer → SimpleTransfer → SimpleTransfer` × 124 (e.g. 0x86bd12499b81b007293f61e006ce5c2d71ec30a34267352c50cc74875af1ef9d)
- `NonEconomic → NonEconomic → NonEconomic` × 37 (e.g. 0x6e26ed930a39f30efe5cde4bc75123ae15a085bae9b705eb0d15e46f47116c88)
- `SimpleTransfer → SimpleTransfer → NonEconomic` × 17 (e.g. 0x93f8013b7cb3fbf42614d802a4d34f2c33640d2045b4529cda5eaddf4fbe1b25)
- `NonEconomic → SimpleTransfer → SimpleTransfer` × 15 (e.g. 0x9e6c87089f3c6f1698a53d265d0db3179bfcb2638b0286a8e070a8051bf4149a)
- `SimpleTransfer → NonEconomic → NonEconomic` × 14 (e.g. 0xe8da65aebebf95f92179418eabbfb77fff41e1043ac5822e40939e358691046c)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 7343031–7343031, 1 txs — Transfer ×1 via ?
- Episode 2: blocks 9211002–9211002, 1 txs — Unclassified ×1 via ?
- Episode 3: blocks 9211337–9211337, 1 txs — Unclassified ×1 via ?
- Episode 4: blocks 10804469–10804469, 1 txs — Unclassified ×1 via ?
- Episode 5: blocks 10804489–10804497, 3 txs — Transfer ×3 via ?
- Episode 6: blocks 10804522–10804526, 2 txs — Wrap ETH ×2 via weth
- Episode 7: blocks 10804595–10804595, 1 txs — Transfer ×1 via ?
- Episode 8: blocks 10804616–10804618, 3 txs — No value movement ×3 via ?

## Portfolio PnL (FIFO, bounded window)

- Realized: $40200.06001495
- Unrealized: $6511.34398089
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
