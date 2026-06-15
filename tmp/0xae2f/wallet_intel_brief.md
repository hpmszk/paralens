# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0xae2fc483527b8ef99eb5d9b44875f005ba1fae13`
**Chain:** Ethereum Mainnet
**Window:** 2026-05-31 → 2026-05-31 (1000 txs, blocks 25214177–25216889, ~0.4 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **55%**

Supporting evidence:
- 98.5% txs have actor ≠ signer (controller/executor pattern)
- structural arb motifs (cyclic/closed flow) present
- 17 distinct protocols touched (cross-venue activity)
- 50 burst clusters (≥3 txs / 50 blocks)

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 99.0%
- Actor ≠ signer: 98.5% | Exactly 1 tx/block: 34.6%
- Median blocks between txs: 3.0
- Unique protocols: 17 | Unique tokens: 277 | Unique actors: 2

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 7.5%
- Cross-pool convergence: 0.1%
- Closed value flow: 4.1%
- Arbitrage-class intents: 30.6%
- Aggregated swap intents: 10.5%

## Protocol affinity (top)

- weth — 754 txs (75.4%)
- uniswap_v2 — 465 txs (46.5%)
- uniswap_v3 — 459 txs (45.9%)
- uniswap_v4 — 339 txs (33.9%)
- uniswap_universal_router — 315 txs (31.5%)
- permit2 — 275 txs (27.5%)
- dodo — 74 txs (7.4%)
- bancor — 26 txs (2.6%)

## Token settlement / inventory

Top outflow (settlement candidates):
- WETH (28.9%)
- USDT (11.8%)
- USDC (11.0%)
- ERC20(0x759F8B...b6e987) (2.4%)
- ETH (1.5%)

Inventory carry between consecutive txs:
- 52.2% of adjacent pairs share a token leg (999 pairs analyzed)
- WETH (20.7% of carries)
- USDC (5.2% of carries)
- USDT (4.5% of carries)
- ETH (1.5% of carries)
- ERC20(0x6B2029...63FEa5) (1.1% of carries)

## Recurring intent sequences (3-tx)

- `Swap → Swap → Swap` × 100 (e.g. 0xde2fdf059ba7b5a5d135f771622e87b986c906bedf255befa415eb2a6228f99c)
- `Swap → Swap → Arbitrage` × 75 (e.g. 0x0e2796de64b3d80e0782115227f66d80b7eec4cf9b254261ff0f87ed41f3e2d6)
- `Arbitrage → Arbitrage → Arbitrage` × 63 (e.g. 0xb698cd8e3c3d9ec6e8b1c99c1c03e8e7c1d11cd52abde74116ecb22a167ef749)
- `Arbitrage → Swap → Swap` × 55 (e.g. 0x9f4a9ed101ae5c4d569dc2b4e94ae924dbd4926d3944600f2d9e5c544434bcc8)
- `Swap → Arbitrage → Arbitrage` × 46 (e.g. 0x96303853be36eee15fb76cb8796890bfe6243ef1e2956bea2d593aa2e9d60b90)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25214177–25214323, 56 txs — Swap ×56 via weth
- Episode 2: blocks 25214350–25214422, 29 txs — Swap ×29 via weth
- Episode 3: blocks 25214438–25214500, 23 txs — Swap ×23 via weth
- Episode 4: blocks 25214514–25214578, 28 txs — Arbitrage ×28 via weth
- Episode 5: blocks 25214591–25215078, 209 txs — Swap ×209 via weth
- Episode 6: blocks 25215091–25215135, 15 txs — Swap ×15 via weth
- Episode 7: blocks 25215160–25215220, 21 txs — Swap ×21 via weth
- Episode 8: blocks 25215238–25215372, 52 txs — Swap ×52 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
