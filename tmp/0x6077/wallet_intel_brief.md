# Wallet Intelligence Brief (pre-computed)

**Wallet:** `0x6077a212c08b711d856263081efcc994b396f7a1`
**Chain:** Ethereum Mainnet
**Window:** 2026-05-25 → 2026-06-11 (1321 txs, blocks 25174275–25292388, ~16.5 days)

## Primary hypothesis (engine-derived)

**MEV Searcher / automated arbitrage** — confidence **60%**

Supporting evidence:
- 99.7% txs have actor ≠ signer (controller/executor pattern)
- 100.0% of active blocks have exactly one tx (bot cadence)
- 4 distinct protocols touched (cross-venue activity)
- 89 burst clusters (≥3 txs / 50 blocks)

Contradicting / ambiguous evidence:
- low arbitrage / aggregated-swap intent rate

## Cross-transaction KPIs

- Classified: 100.0% | Flagged: 99.7%
- Actor ≠ signer: 99.7% | Exactly 1 tx/block: 100.0%
- Median blocks between txs: 57.0
- Unique protocols: 4 | Unique tokens: 50 | Unique actors: 3

## MEV / automation signals

- Flash loan txs: 0.0%
- Cyclic arbitrage txs: 0.0%
- Cross-pool convergence: 0.0%
- Closed value flow: 0.0%
- Arbitrage-class intents: 0.0%
- Aggregated swap intents: 11.5%

## Protocol affinity (top)

- uniswap_v3 — 986 txs (74.6%)
- weth — 930 txs (70.4%)
- uniswap_v2 — 330 txs (25.0%)
- lido — 2 txs (0.2%)

## Token settlement / inventory

Top outflow (settlement candidates):
- ETH (66.7%)
- WETH (34.0%)
- USDC (7.6%)
- ERC20(0x2260FA...c2C599) (6.3%)
- DAI (5.4%)

Inventory carry between consecutive txs:
- 12.7% of adjacent pairs share a token leg (1320 pairs analyzed)
- WETH (11.1% of carries)
- USDC (0.5% of carries)
- ERC20(0x2260FA...c2C599) (0.3% of carries)
- DAI (0.2% of carries)
- ERC20(0x458048...cbAf78) (0.2% of carries)

## Recurring intent sequences (3-tx)

- `Swap → Swap → Swap` × 906 (e.g. 0xd473179eab47dca2103c83ee06740c7fa417def1ecd1d5cff06eb490adb57ed1)
- `Swap → AggregatedSwap → Swap` × 122 (e.g. 0x87acf645ff76c491afe0c0f966aa7a659ad229fdf64d0c38b620446ed298d684)
- `AggregatedSwap → Swap → Swap` × 116 (e.g. 0x05a1ccba8997b0460aa1b68778cc529195f06dcaefdab46dbcd6fc011408ccb7)
- `Swap → Swap → AggregatedSwap` × 114 (e.g. 0x2bfe0cd6dcee7af189b90e0452d00b9695e59f617cbc6a2e72e350eeb1a6d6af)
- `AggregatedSwap → Swap → AggregatedSwap` × 20 (e.g. 0x26dc2321518b8a614632b7f524639a4fcb4604312e98ee19f7745099199e4de3)

## Activity episodes (cross-tx clusters)

Episodes group txs within ≤12 blocks. Use `wallet_episodes.csv` for the full table.

- Episode 1: blocks 25174275–25174275, 1 txs — Swap ×1 via weth
- Episode 2: blocks 25174307–25174307, 1 txs — Swap ×1 via weth
- Episode 3: blocks 25174592–25174592, 1 txs — Swap ×1 via weth
- Episode 4: blocks 25175108–25175108, 1 txs — Swap ×1 via weth
- Episode 5: blocks 25175187–25175187, 1 txs — Swap (via aggregator) ×1 via uniswap_v2
- Episode 6: blocks 25175318–25175318, 1 txs — Swap ×1 via weth
- Episode 7: blocks 25175340–25175340, 1 txs — Swap (via aggregator) ×1 via weth
- Episode 8: blocks 25175626–25175626, 1 txs — Swap ×1 via weth

## Portfolio PnL (FIFO, bounded window)

- Realized: —
- Unrealized: —
- Note: FIFO cost basis over the analyzed transactions only — lots acquired before this window carry no basis, so realized PnL on them reads as full proceeds. Unrealized PnL marks open lots to the latest on-chain price.

## Data quality caveats

- Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.
- Portfolio PnL uses FIFO over the analyzed window only; pre-window acquisitions have no cost basis.
- Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.
