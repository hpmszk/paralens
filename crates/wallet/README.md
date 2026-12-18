# Wallet Intelligence

> **Who is this address, and are they any good?**
> The wallet layer fetches every transaction an address touched, classifies each
> one with the transaction engine, and rolls the results up into scored
> behavioral archetypes, MEV signals, and — the hard part — **provably-correct
> PnL** that is continuously reconciled against on-chain balances.

- **Crate:** `paralens-wallet` (`crates/wallet/`, depends on `paralens-txn`) —
  `position_accounting/`, `reconciliation/`, `persistence/`, `presentation/`.
  The HyperSync query builders it consumes stay in core
  (`crates/txn/src/wallet_query.rs`), alongside `profile/`.
- **Primary entry points:** `fetch_wallet` binary (report bundle),
  `build_wallet_intel()` (aggregation), `reconcile` binary (truth check).

## 0. Why this layer is the trust engine

The wallet layer is where ParaLens earns the right to call itself
*intelligence*. Anyone can list a wallet's transactions. The value is in three
things competitors get wrong:

1. **A complete, atomic, per-tx ledger** (inherited from the engine): native ETH
   and internal transfers included; flash loans netted, not double-counted.
2. **PnL that survives the long tail:** FIFO lots + a **sellability haircut** so
   that a wallet holding $10M of an unsellable honeypot token does not top the
   smart-money leaderboard.
3. **Reconciliation against chain truth:** computed balances must equal on-chain
   `balanceOf`. Drift is treated as a defect and a backlog item, not ignored.

If a smart-money list is visibly wrong twice, the customer churns. This layer
exists to make sure it isn't.

## 1. Data flow

```
HyperSync wallet index            (crates/txn/src/wallet_query.rs + datastore)
   │  every tx where wallet is from/to, newest-first, cached as Parquet
   ▼
fetch_wallet  ── per tx ──►  analyze_transaction()  (the engine, L0–L6)
   │                              │
   │                              ▼
   │                         WalletClassifyRowV4   (85-column per-tx projection)
   │                              │
   ├──► build_wallet_intel() ──► WalletIntelReport (archetypes, MEV, protocols,
   │                              temporal, episodes, tokens, PnL summary)
   ├──► position_accounting  ──► FIFO lots ► realized + unrealized (sellable) PnL
   └──► reconciliation       ──► computed balances vs on-chain balanceOf → Drift
```

## 2. Ingestion — `wallet_query` + `datastore`

HyperSync `Query` builders discover and enrich a wallet's transactions:

| Function | Purpose |
|----------|---------|
| `wallet_index_query(addrs, from, to)` | Lightweight: every tx where the wallet is sender **or** recipient (`and_from` OR `and_to`); hash + block metadata only. |
| `wallet_enrichment_query(addrs, from, to)` | Full `JoinMode::JoinAll` — blocks, txs, logs, traces — so per-tx L0 reads are local. |
| `transaction_by_hash_query(hash)` | Single-tx full enrichment. |
| `hypersync_chunk_stats`, `wallet_transactions_from_response`, `take_recent`, `unique_wallet_transaction_count` | Response parsing + windowing helpers. |

**The same `and_to(contracts)` builder generalizes from a wallet list to any
contract set**, so the same ingestion path covers "every tx touching this
contract" as well as "every tx touching this wallet".

Storage is tiered (`DataStore`, schema v2, `PARALENS_STORAGE_BACKEND=local|s3|
r2|supabase`): HyperSync chunks persist as Parquet blobs; trace RPC responses
cache under `chainnodes/`; a deduped `Vec<WalletTxRef>` caches for fast replay.
Env: `ENVIO_API_TOKEN`, `HYPERSYNC_URL` (default `https://eth-traces.hypersync.xyz`).

## 3. Per-tx projection — `WalletClassifyRowV4`

[`crates/wallet/src/presentation/intel_row.rs`](../wallet/src/presentation/intel_row.rs).
`wallet_classify_row_v4(analysis, registry, ctx)` flattens a `TransactionAnalysis`
into an **85-column** schema-v4 row (`SCHEMA_VERSION = 4`). This is the atomic
unit that both the CSV export and the intel aggregation consume.

Field groups (see `CSV_HEADER` in `report/mod.rs`):

- **Identity/classification:** `hash`, `intent_kind`, `intent_status`,
  `matched_rule`, `primary_motif_ids`, `secondary_motif_ids`, `fragment_details`.
- **Attribution:** `signer`, `actor`, `tx_to`, `intent_actor_matches_signer`,
  `behavioral_tags`.
- **Economics:** `fee_usd`, `received_usd`, `net_tx_usd`, `net_usd_before_gas`,
  `structural_profit_*`, `realized_pnl_*`, `price_snapshot_id`, `priced`,
  `review_reasons`, `legacy_pnl_usd`.
- **Protocols/tokens:** `protocols`, `routers`, `contracts_called`,
  `semantic_scopes`, `asset_relations`, structured `token_in/out_*`, `nft_assets`,
  `v4_pools`.
- **MEV booleans:** `has_flash_loan_motif`, `has_cyclic_arbitrage`,
  `has_cross_pool_convergence`, `has_closed_value_flow`, `actor_ne_signer`, …
- **Trace metrics & registry coverage:** `tvfg_nodes`, `internal_eth_transfer_count`,
  `contracts_created`, `registry_conflicts_count`, `structural_motifs_without_registry`.

`derive_behavioral_tags` emits human tags: `swap`, `arbitrage`, `mev_bundle`,
`liquidation`, `bridge`, `liquidity`, `lending`, `approval`, `nft`,
`treasury_sweep`, `flash_loan`, `cyclic_arbitrage`, `protocol_swap`,
`actor_ne_signer`, …

## 4. Aggregation — `build_wallet_intel()`

[`crates/wallet/src/presentation/report/wallet_intel.rs`](../wallet/src/presentation/report/wallet_intel.rs)
(~1,966 lines). `build_wallet_intel(meta, rows, pnl) -> WalletIntelReport`
(`schema_version = 1`). This is the analytical heart of the wallet layer.

`WalletIntelReport` sections: `observation` (window), `kpis`,
`archetype_hypotheses`, `temporal`, `protocols`, `tokens`, `execution`,
`mev_signals`, `intent_sequences`, `token_continuity`, `episodes`,
`portfolio_pnl`, `data_quality`.

Renderers: `render_intel_json`, `render_intel_brief_md`, `render_episodes_csv`,
`render_ai_analyst_prompt`, `render_analytics_html`.

### 4.1 KPIs (`WalletKpis`)

`classified_pct`, `flagged_pct`, `unique_intents/protocols/tokens/actors/signers`,
`actor_ne_signer_pct`, `one_tx_per_block_pct`, `median_blocks_between_txs`,
`total_gas_usd`, `total_net_usd`.

### 4.2 The six scored archetypes

`score_archetypes()` produces ranked `ArchetypeHypothesis { archetype,
confidence_pct, supporting_evidence, contradicting_evidence }`. Scoring is
**additive, transparent, and evidence-backed** (each signal contributes points
*and* a human-readable reason), capped per archetype:

| Archetype | Cap | Key positive signals |
|-----------|-----|----------------------|
| **Exploit / Funds Movement** (flagged) | 98 | publicly flagged (+70); flagged counterparties (+20); large (≥100 ETH) transfers; round-number ETH hops; ETH-only + EOA-direct settlement; EIP-7702 delegated EOA |
| **MEV Searcher / automated arbitrage** | 95 | actor≠signer >50% (+25); one-tx-per-block >70% (+20); flash loan >5% (+15); cyclic/closed-flow motifs (+15); AggregatedSwap >40%; ≥4 protocols; burst clusters |
| **Aggregator-routed swapper / routing bot** | 90 | AggregatedSwap >50% (+35); ≥2 routers (+20); ≥5 protocols; high median contracts/tx |
| **Liquidation searcher** | 85 | Liquidation intent >10% (+40); flash+liquidation co-occurrence (+20); deep call stacks |
| **Retail / discretionary trader** | 80 | actor=signer (+25); irregular cadence; no MEV motifs (+20); simpler contract touch |
| **Treasury / operational wallet** | 70 | median blocks-between-txs >500 (+25); low swap/arb intent share |

Contradicting evidence is tracked too, so a confidence number can be *defended*,
not just displayed. This is what makes the smart-money classification credible to
a protocol team.

**All six are execution-shaped** — they describe how a wallet *trades*. A wallet
that supplies collateral, borrows against it and does nothing else scores
nothing anywhere and falls through to `Unknown`. Two refinements in
[`kind.rs`](../wallet/src/wallet_engine/kind.rs) close that, both applied
after the scorers because neither is decidable from execution signals alone:

| Refinement | Promoted from | Requires |
|---|---|---|
| **`SmartMoney`** | trader-ish kinds | a priced realized-PnL track record (L10 economics) |
| **`LeveredLender`** (`WalletCategory::Capital`) | `Unknown`, `RetailTrader`, `ActiveTrader` | debt held beside supply on ≥50% of venues (position features) |

`LeveredLender` never overwrites a searcher, an exploiter or a treasury:
leverage is a weaker claim than any of those. It carries the same additive
confidence and supporting/contradicting evidence as the six base archetypes —
positions unwound inside the window, or peak exposure that did not survive it,
argue *against* the verdict and are recorded.

### 4.3 MEV signals, episodes, sequences

- **`MevSignals`** — percent of txs with flash loan / cyclic arbitrage /
  cross-pool convergence / closed value flow / arbitrage intents / aggregated
  swaps / liquidations.
- **Episodes** (`ActivityEpisode`) — txs within ≤12 blocks are grouped into a
  behavioral episode (with dominant intent, protocols, tokens, flash-loan/arb
  flags, and a generated summary).
- **Intent sequences** — top 15 three-tx sliding windows of intent labels
  (behavioral fingerprint).
- **Temporal** (`TemporalAnalysis` / `DailyActivity`) — txs/day, burst clusters,
  active weekdays, per-day top intent + flash-loan/arb counts. **`DailyActivity`
  is directly reused at protocol grain.**

## 5. Position accounting — `crates/wallet/src/position_accounting/`

[`engine.rs`](../wallet/src/position_accounting/engine.rs) (~1,128 lines) et al.
Multi-tx **FIFO lot accounting** over the finalized L6 `TransactionEconomicOutcome`
artifacts. This is where real PnL is computed.

### 5.1 Model

- **`InventoryLot`**: `{ id, subject, asset: LaneId, quantity_remaining,
  acquisition_cost, acquisition_block, acquisition_report_hash }`.
- **`AccountingPolicy`**: `{ policy_id, lot_selection, mark_policy }`.
  `LotSelectionMethod`: `Fifo | Lifo | WeightedAverageCost | SpecificIdentification`.
  `MarkPolicy`: `Cost | MarkToMarket`.
- **`PositionAccountKind`**: `Lp | Lending | Debt | Leveraged | BridgeReceivable | Nft`.
- **`RealizationEvent`**: `{ disposal hash, subject, asset, quantity,
  matched_lots, proceeds, cost_basis, realized_pnl }`.

### 5.2 Replay

```rust
pub fn replay_all(engine, store, policy, source) -> Result<Option<ReplayCursor>, ReplayError>;
```

Inflows push a new lot with `acquisition_cost = priced.quote_value`; outflows
`dispose()` consume lots FIFO (or per policy) and emit a `RealizationEvent` with
`realized_pnl = proceeds − cost_basis`. `InMemoryPositionStore` checkpoints after
every block so reorgs rewind exactly (`CheckpointReorgHandler`); `PgPositionStore`
persists cursor, inventory **and position accounts** to Postgres for the
server/worker path. A reorg rewind moves both sides together — `checkpoint`
snapshots positions alongside inventory into `position_checkpoints.positions`,
and `rewind_to_block` deletes and restores both. Before 2026-09-23 it restored
only inventory, so after a rewind the two sides described different blocks.

### 5.2a Position trajectories — `position_accounting/trajectory.rs`

`PositionAccount` carries the *terminal* balance of one position side. That
cannot answer how long a position was held, how large it got, or whether it
survived a campaign — so the replay also folds a **trajectory**:

```rust
pub struct PositionTrajectory { subject, key: PositionKey, points: Vec<PositionPoint> }
pub struct PositionKey        { venue: B256, kind: PositionAccountKind, asset: LaneId }
```

One point per *change*, so an untouched position costs one point rather than one
per transaction. `balance_at`, `max_balance`, `final_balance`, `held_blocks`,
`fully_exited` read the step function; `PositionHistory` splits `supply_side()`
from `debt_side()` and enumerates `venues()`.

This is the cross-transaction analogue of the incentives crate's `BalanceSeries`,
differing in provenance: `BalanceSeries` rebuilds an ERC-20 balance from raw
`Transfer` logs, while a trajectory is folded from **classified** position
deltas, so it knows the venue, the side, and the protocol semantics behind every
step. Peak vs terminal exposure is the distinction a retention measure needs — an
address that supplied $900 and left looks identical to one that never arrived if
you only store the closing balance.

```rust
pub fn compute_wallet_economics_with_positions(..) -> (WalletEconomics, WalletPositions);
```

### 5.2b Position features — `wallet_engine/positions.rs`

`PositionFeatures` summarizes the trajectories structurally: `venues`,
`levered_venues` / `levered_venue_pct`, `supply_after_borrow_cycles`,
`position_persistence`, `fully_exited_pct`, `retained_exposure_ratio`. They are
appended to `FeatureVector` (13 execution dimensions + 5 position dimensions =
18) and are what `LeveredLender` is scored from.

**There is deliberately no USD leverage ratio here.** The ledger holds balances
in each asset's own base units, so summing 0.2 cbBTC and 9,202 USDC into a
"gross" is a category error, not an approximation — a leverage *ratio* needs
priced lanes the window may not have. So this layer reports what needs no
prices: which venues carry debt beside supply, how long positions were held, how
much of peak exposure survived. A levered address is visible without a number
being invented for it; valuation belongs to the layer that owns prices.

Two names say exactly what they measure, and no more.
`supply_after_borrow_cycles` is an **alternation count, not a proof of
funding** — proving the borrowed value funded the next deposit needs value
tracing this layer does not do. `levered_venues` is counted **per venue**,
because supplying on one market while borrowing on another is two unlevered
positions, not one levered one.

One replay, both answers — a second replay would be a second chance to disagree
with the first. `WalletAnalysis.positions` carries the result, and `fetch_wallet`
persists the accounts through `Persistence::persist_position_accounts` when
`DATABASE_URL` is set. **Coverage caveat:** trajectories exist only where L6
attached position quantities, which in practice today means Morpho — the generic
edge path in `attach_quantities` is unpinned by any non-Morpho fixture.

### 5.3 The sellability haircut (G3) — `haircut.rs`

**The most important number-quality decision in the product.** Illiquid, scam,
and honeypot tokens can show enormous "value" in a manipulated thin pool. Without
a haircut, phantom gains from unsellable tokens dominate PnL and make
smart-money scores garbage.

**Invariant:** discount **open-holding marks only** — never cost basis, never
realized fills.

```rust
pub fn sellability_bps(confidence: PriceConfidence, liquidity_usd: Option<u64>) -> u32;
pub fn price_haircut_bps(price: &PinnedPrice) -> u32;
pub fn apply_bps(value: &FixedPointAmount, bps: u32) -> FixedPointAmount;
```

| Confidence | Liquidity | Retained (bps, 10_000 = full) |
|------------|-----------|-------------------------------|
| High | any | 10_000 |
| Medium | ≥$1M / ≥$100K / else | 10_000 / 9_000 / 7_500 |
| Low | ≥$1M / ≥$100K / ≥$10K / else | 8_000 / 5_000 / 2_000 / 500 |

### 5.4 PnL surface

```rust
unrealized_pnl_for_account(account, snapshot)            // mark(open) − cost
sellable_market_value_for_account(account, snapshot)     // Σ haircut(mark) per lot
unrealized_pnl_for_account_sellable(account, snapshot)   // sellable_value − cost  ← ranking metric
unrealized_pnl_for_subject(store, subject, snapshot)
```

**`unrealized_pnl_for_account_sellable` is the smart-money ranking metric** used
by the protocol layer: it credits only value the wallet could actually realize.

## 6. Pricing — tiered and recursive

`crates/txn/src/pricing/mod.rs` (vocabulary) + `crates/txn/src/economic_valuation.rs` (~2,005 lines,
live snapshot). Four tiers:

1. **Liquid + oracle** (ETH, blue chips, stables) — Chainlink feed keyed by
   block. Stables are *assessed*, not hardcoded to $1 (`assess_peg`) so depegs
   are caught exactly when PnL matters most.
2. **DEX-liquid, no oracle** — derive price from pool reserves at that block. For
   a swap, the realized execution price **is** truth (including any MEV/sandwich
   slippage the wallet actually ate).
3. **Receipt / LP / vault tokens** — *compute* redemption value, **recursively**,
   descending the stack (Curve LP → underlying, ERC-4626 `convertToAssets`,
   wstETH → stETH → ETH) via registry `AssetRelation`s until base-priced assets
   are hit.
4. **Long tail** — illiquid/scam tokens get the sellability haircut (§5.3).

`PriceFailure` enumerates the honest failure modes (`UnsupportedAssetKind`,
`EthUsdUnavailable`, `NoLiquidPool`, `RegistryUnderlyingUnpriced`, …), so an
unpriced asset is *reported*, not silently zeroed.

### Portfolio PnL — `crates/wallet/src/presentation/report/pnl.rs`

`compute_portfolio_pnl(wallet, chain_id, records, latest_prices) -> PortfolioPnl`
(FIFO, mark-to-market). Emits `{ realized_usd, unrealized_usd, realized_disposals,
note }`. The `note` states the window-bounded cost-basis caveat explicitly —
honesty over false precision.

## 7. Reconciliation — the truth-core (G0)

[`crates/wallet/src/reconciliation/`](../wallet/src/reconciliation/). The keystone that makes the
whole layer trustworthy: **the chain is a free, perfect oracle.** For any
`(subject, asset, block)`, computed balance must equal on-chain balance.

```rust
// truth.rs — the oracle
trait BalanceTruth { erc20_balance(token, holder, block); native_balance(holder, block); }
struct RpcBalanceTruth;      // archive JSON-RPC
struct FixtureBalanceTruth;  // map-backed for tests

// drift.rs — mismatch detection
pub async fn reconcile(subject, block, computed, lane_assets, truth, classifier, epsilon)
    -> Result<Vec<Drift>>;

struct Drift { subject, block, token, native, computed, onchain, diff, cause }
enum DriftCause { UntracedNativeEth, RebaseSuspected, FeeOnTransferSuspected,
                  UnmodeledReceiptOrLp, Unknown }
```

Drift is `|computed − onchain| > epsilon`, ranked by size, each tagged with a
probable cause via `RegistryTokenClass` (rebasing / fee-on-transfer / receipt-LP
from the registry). **`DriftCause` is the product roadmap:** every failing wallet
points at the exact edge case to build next. `DriftReport.is_green()` gates
correctness.

`replay.rs` bridges to position accounting (`reconcile_wallet` replays computed
balances via FIFO then reconciles); `lane_map.rs` maps `LaneId → AssetId`.

### The `reconcile` binary (G0b)

[`apps/cli/src/bin/reconcile.rs`](https://github.com/hpmszk/paralens/blob/archive/paralens-txn-engine/apps/cli/src/bin/reconcile.rs) — end-to-end truth check for one
wallet at one block:

```bash
cargo run --bin reconcile -- --wallet 0x… --from-report tmp/<dir>
cargo run --bin reconcile -- --wallet 0x… --block N --truth-rpc $ARCHIVE 0xTX1 …
```

It analyzes each tx, builds `ReplayRecord`s, replays FIFO balances, reconciles
against `RpcBalanceTruth`, and prints a JSON `DriftReport` (✅ if green). **This is
the tool that proves the numbers behind any smart-money claim** — the protocol
layer's top-wallet list is only as trustworthy as the reconcile output for its
top entries.

## 8. The report bundle — `fetch_wallet --report`

[`apps/cli/src/bin/fetch_wallet.rs`](https://github.com/hpmszk/paralens/blob/archive/paralens-txn-engine/apps/cli/src/bin/fetch_wallet.rs) (+ `classify_tui.rs` for
the live TUI). `--report <dir>` runs headless and writes, via
`presentation::report::write_report`:

| File | Content |
|------|---------|
| `wallet_report.csv` | 85-column v4 per-tx rows |
| `wallet_report.html` | Customer summary + review queue + optional PnL |
| `wallet_intel.json` | `WalletIntelReport` |
| `wallet_intel_brief.md` | Pre-digested analyst brief |
| `wallet_analytics.html` | Cross-tx dashboard (shared design system) |
| `wallet_episodes.csv` | Activity episodes |
| `ai_analyst_prompt.md` | AI workflow prompt |
| `registry_candidates.yaml` | Auto-accumulated touched addresses for human registry review |

`ReplayRecord`s persist to Postgres when `DATABASE_URL` is set (`Persistence`,
`tx_outcomes` table). Every number in a rendered report must come from the
bundle itself (`wallet_intel.json`, `wallet_report.csv`), with the FIFO,
in-window, and heuristic caveats stated explicitly rather than implied.
