# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x4d521577f820525964c392352bb220482f1aa63b`
**Chain:** Ethereum Mainnet
**Window:** 2025-04-07 → 2026-06-18 (1000 txs, blocks 22220392–25344694, ~436.6 days)

## Primary hypothesis (engine-derived)

**Retail / discretionary trader** — confidence **45%**

Supporting evidence:
- actor usually equals signer (EOA-direct)
- no MEV structural motifs

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 95.0%
- Actor ≠ signer: 0.0% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 1481.0
- Unique protocols: 10 | Unique tokens: 10 | Unique actors: 16

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.5%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 10.9%

## Protocol affinity (top)

- weth — 957 txs (95.7%)
- uniswap_v2 — 733 txs (73.3%)
- uniswap_v3 — 225 txs (22.5%)
- 1inch — 7 txs (0.7%)
- uniswap_universal_router — 5 txs (0.5%)
- uniswap_v4 — 5 txs (0.5%)
- aave_v3 — 1 txs (0.1%)
- lido — 1 txs (0.1%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (98.5%)
- ERC20(0x8d0D00...f08B0d) (0.2%)
- ERC20(0x0FB1EE...a8d88a) (0.1%)
- ERC20(0x2260FA...c2C599) (0.1%)
- ERC20(0x4d5F47...C514E8) (0.1%)

Inventory carry between consecutive txs:
- 0.1% of adjacent pairs share a token leg (999 pairs analyzed)
- ETH (0.1% of carries)

## Recurring intent sequences (3-tx)

- `Swap → Swap → Swap` × 632 (e.g. 0xb2abf78da30d7fd365072501666e9807e041cdf70bfb8ff63d0ecf627ac4eb45)
- `AggregatedSwap → Swap → Swap` × 76 (e.g. 0xb965aa10844869ca97d08cf750ed46f828797639502892f7c7ec0906fbc17894)
- `Swap → Swap → AggregatedSwap` × 71 (e.g. 0x8554c7fe8222ac5657a8f09aa6a8256618370f5db10a6b063046aa2dbc80be17)
- `Swap → AggregatedSwap → Swap` × 64 (e.g. 0xdc227efa308c6c206bd1d10ff00507f9ff01f5e5b16f01329d26843f60b0b995)
- `Swap → Swap → SimpleTransfer` × 23 (e.g. 0xb58c191bc0fa2c6806fd882dcfa3e8a3f9c7dda32ec26dd89c6091869eaa13a6)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 22220392–22220392, 1 txs — Swap ×1 via weth
- Episode 2: blocks 22220436–22220436, 1 txs — Swap ×1 via weth
- Episode 3: blocks 22220733–22220733, 1 txs — Swap ×1 via weth
- Episode 4: blocks 22220775–22220775, 1 txs — Swap ×1 via weth
- Episode 5: blocks 22224177–22224177, 1 txs — Swap ×1 via weth
- Episode 6: blocks 22226250–22226250, 1 txs — Swap ×1 via weth
- Episode 7: blocks 22236915–22236915, 1 txs — Swap ×1 via weth
- Episode 8: blocks 22238593–22238593, 1 txs — Swap ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: $-8273.2872078
- Unrealized: $-15011.2170818
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
