# ParaLens Roadmap — transaction → wallet

> **⚠ Status (2026-07): largely superseded.** ParaLens narrowed to a two-layer
> product (transaction engine → wallet analytics). The protocol/Morpho phases,
> portfolio-PnL, and smart-money items below were **removed** from scope; see
> [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md). Treat those items as
> historical.

This document supersedes the *Status* lines of the original feature specification
(L0 substrate / L1 profile / Tier 1–2 detectors / L3 amplifiers). The spec's
feature definitions, decision framing, and trap list remain the reference; its
current-state claims were re-baselined against the code in July 2026.

**Frame (unchanged from the spec):** Morpho-shaped, generalize on demand. Every
feature states what it measures, the curator decision it informs, a concrete
algorithm, an oracle that proves it correct, and the specific false-positive
trap. Nothing ships without its oracle.

---

## Current state (verified, not the spec's stale view)

| Spec item | Spec said | Actual |
|---|---|---|
| L0.1 discovery | "engine can't discover; first missing piece" | Partial: `wallet_index_query` discovers `tx.from OR tx.to` only ([wallet_query.rs](../crates/core/src/wallet_query.rs)); log/trace-participant txs missed; no completeness check |
| L0.2 lots + PnL | "does not exist; core build" | **Built**: FIFO/LIFO/WAC `LotReplayEngine`, haircuts, valuation refusals, reorg checkpoints ([position_accounting/](../crates/wallet/src/position_accounting/)) — fungible inventory only; `DebtLot` defined but unused |
| L0.3 position & health | "needs a Morpho-state adapter" | Still true: `MarketParams.oracle`/`irm`/`lltv` stored but never read; no health factor, no per-(market,owner) state |
| L0.4 reconciliation | "does not exist; highest priority" | **Built**: replay vs `balanceOf`/`eth_getBalance`, `BalanceTruth` trait (Rpc+Fixture), `DriftCause` attribution ([reconciliation/](../crates/wallet/src/reconciliation/)) |
| L1.1 roles | "needs Morpho registry" | Heuristic archetypes exist (`wallet_intel.rs`); typed role *sets* not yet |
| L1.2–L1.6 profile | "needs L0" | Heuristic episodes (12-block gap), affinity, intent 3-grams exist; not position-grounded |
| T1.1 looper | "partial within-tx" | Not built: L5 `rule_leveraged_position_open` matches exactly one Borrow+Deposit pair; no iteration counting |
| T1.2 circular collateral | "partial and hardest" | Not built; gated on the Stream/xUSD backtest (P8) |
| T1.3 bad-debt-builder | "per-tx failed-liq exists" | True: `RevertedLiquidationCall` decode + `reverted_market_id` column; no health series yet |
| T1.4 liquidator reliability | "mostly doable; ship first" | **Shipped**: `LiquidatorStat` (liqs/markets/seized/failed/revert_rate), failed-liq clusters, bad-debt findings ([liquidations.rs](../crates/protocol/src/liquidations.rs), [findings.rs](../crates/protocol/src/findings.rs)) |
| T1.5 entity resolution | "needs cross-wallet stream" | Not built |
| T2.1 curator rotation | "needs L0" | **Shipped**: [vaults.rs](../crates/protocol/src/vaults.rs) + baseline deviation "rotation into never-held market" — coverage limited to registry-known vaults |
| T2.2–T2.4 | "needs L0" | Baseline z-deviations (withdrawal velocity, dormant reactivation, new whale) shipped; provenance and curator PnL not |
| L3 amplifiers | "gated on labels" | Correctly gated; no work until P7/P8 produce labels |

Durability holes found in the audit: `realization_events` and `wallet_runs`
tables exist but nothing writes them; `PgPositionStore::rewind_to_block` is a
destructive reset, not a rewind; MetaMorpho vault coverage is 22 hardcoded YAML
entries with no factory discovery.

---

## Architecture (end state)

Dependency direction stays **protocol → wallet → core**. The protocol crate
stays a feed-only aggregator (no RPC, no wallet dep): new wallet-layer signals
reach it as feed columns, never as calls. Every on-chain-truth adapter follows
the `BalanceTruth` pattern ([reconciliation/truth.rs](../crates/wallet/src/reconciliation/truth.rs)):
a trait with an `Rpc*` impl and a map-backed `Fixture*` impl, so the corpus and
all wallet tests stay hermetic.

| Crate | Owns after all phases |
|---|---|
| core | `morpho/` module dir: `health.rs` (pure HF math finally reading `oracle`/`lltv`), `VaultRegistry`; `wallet_query.rs` union discovery + factory scan; L4 `RecursiveLeverageLoop` motif; quantified `position_deltas` |
| wallet | `morpho_state/` (`MorphoState` trait: `oracle_price`/`position`/`market`); `discovery.rs` (`DiscoveryTruth` nonce check + completeness report); debt/collateral lots; `roles.rs` (role sets), `timeline.rs`; `detectors/` (looper, bad_debt, liq_survival); `entity/` (funding edges, hub blacklist, union-find); `provenance.rs` |
| protocol | consumes new feed columns; `vaults.rs` reads the discovered `VaultRegistry` (YAML = labels overlay) |
| apps | `reconcile --positions`; `backtest_circular` bin (T1.2 study) |

Why the Morpho adapter splits core/wallet and is neither a new crate nor in
protocol: the health math is pure given `(MarketParams, shares, totals, price)`
and belongs in core next to `MarketParams`; the RPC truth adapter belongs in
wallet, which owns the reconciliation-truth pattern; protocol must stay
feed-only; a fourth crate adds boundary ceremony with no enforcement benefit.

### Trap → guard map (non-negotiable, enforced in code not convention)

| Spec trap | Code guard |
|---|---|
| Cross-market "wallet health" invents safety | Health API is keyed `(market_id, owner)`; no aggregate exists |
| One label per wallet | Roles are `HashSet<Role>`; archetypes are ranked hypotheses over roles |
| Hub contamination in clustering | `entity::cluster()` only accepts post-blacklist edges (degree rule + `infra.rs`/`flagged.rs` seeds) |
| Fabricated prices | Valuation refuses (`EconomicRefusal`); coverage reported, never silently dropped |
| Immaterial alerts | Every finding/cohort/deviation carries explicit min-n and USD-floor constants |
| Flagging every leveraged farmer | Looper motif requires N≥2 same-market iterations; flash-loan single-shot excluded; magnitude gated on P3 health |
| Blaming liquidators for market freezes | Reliability stats carry market-context (failed-cluster co-occurrence) before naming a liquidator |

---

## Phases

Each phase is a shippable correctness gate with its own oracle. Sizes: S/M/L.

### P1 — T1.4 hardening + durability (S/M) — in progress
Persist `realization_events` + `wallet_runs` (tables exist, nothing writes
them); true checkpoint rewind in `PgPositionStore`; MetaMorpho vault discovery
via factory `CreateMetaMorpho` scan (YAML's 22 vaults become a labels overlay);
min-n/materiality audit of every cohort/deviation/finding.
**Oracle:** corpus untouched and green; realization-event count == emissions
over a replayed wallet; discovered vault set ⊇ the 22 YAML vaults;
rewind-then-replay lot state identical to fresh replay.

### P2 — L0.1 discovery completeness (M)
`wallet_activity_query`: union of tx.from/to, log-topic participant (padded
address in topics 1–3 — catches ERC-20 `Transfer.to`, Morpho
`onBehalf`/`receiver`/`borrower`), and trace participant; deduped by hash.
**Default ON with filtering**: log-participant txs kept only when they touch a
registry-known protocol or move value above a dust floor. New
`wallet/src/discovery.rs`: `DiscoveryTruth` (Rpc = `eth_getTransactionCount`,
Fixture = map); completeness report is a first-class `fetch_wallet` output.
**Oracle:** nonce check exact for sent txs (hard equality); strict-superset A/B
on 3–5 known wallets with every extra tx explainable; `DriftCause` rate drops
for incoming-only wallets.

### P3 — Morpho-state adapter + health (L) — the Morpho-specific build
`core/src/morpho/health.rs`: `toAssetsUp` shares math ported with Morpho Blue's
own test vectors; `health_factor(collateral, oracle_price /*1e36*/, lltv,
borrow_assets)`; liquidation distance. `wallet/src/morpho_state/`: `MorphoState`
trait (three `eth_call`s: `position(bytes32,address)`, `market(bytes32)`,
oracle `price()`) + Rpc/Fixture impls; per-(wallet, market) health series
sampled at touch-blocks, each sample tagged `fresh|stale`. No IRM accrual
replication in v1 (deferred).
**Oracle:** every corpus liquidation fixture shows HF < 1.0 at block−1 via
committed `FixtureMorphoState` data; healthy fixtures HF > 1.0; event-replayed
position vs `position()` at a checkpoint, reported through the `DriftCause`
shape.

### P4 — Position-level accounting (L)
Quantify `position_deltas` from decoded `MorphoAction`s; activate `DebtLot`:
open on borrow (basis in assets, denominated per-share), FIFO-retire on repay,
seize collateral / retire debt / tag `bad_debt` residue on liquidation.
`(market, owner)` accounts persisted; `position_accounts()` stops returning
empty. Reverted txs open nothing.
**Oracle:** replayed **shares** exactly equal `position()` at the checkpoint
block (integer equality, no tolerance) via `reconcile --positions`; corpus
morpho fixtures gain wallet-layer lot-transition tests.
**Guard:** debt and collateral never net against each other or fungible
inventory; each `(market, owner)` account is its own reconciliation unit.

### P5 — L1 roles + timeline (M)
`wallet/src/roles.rs`: role set {Borrower, Supplier, CollateralSupplier,
Liquidator, Curator, VaultDepositor, LiquidationTarget} from existing per-tx
Morpho columns. `timeline.rs`: ordered stream joining tx outcomes + position
snapshots + health samples — the evidence room a finding opens into. Roles
become feed columns; protocol cohorts consume roles instead of re-inferring;
an archetype claim must cite the role set.
**Oracle:** role assertions on committed fixture bundles (a wallet with borrow
and liquidate history gets both roles); deterministic timeline ordering.

### P6 — T1.1 looper + T1.3 bad-debt-builder + liq-survival (L)
Core: L4 `RecursiveLeverageLoop { iterations, market_id }` — N≥2 ordered
(supplyCollateral → borrow) iterations on the same market within one tx, from
`MorphoActionRef` ordering + frame scopes; N=1 stays `LeveragedPositionOpen`.
Corpus fixtures per THE RULE: a real recursive-loop tx *and* a false-positive
pin asserting single-pair fixtures do not emit it. Wallet:
`detectors/{looper,bad_debt,liq_survival}.rs` over the timeline — across-tx
loop cycles; health drifting to 1.0 with growing debt and no repays;
per-borrower survived-liquidation counts.
**Oracle:** self-supervised backtest — every wallet later liquidated with
`badDebt > 0` in the historical window is a positive label; committed
precision/recall report is the acceptance gate.

### P7 — T1.5 entity resolution (M)
`wallet/src/entity/{funding,hubs,cluster}.rs`: funding edge = earliest incoming
transfer before first outgoing tx; hub blacklist (degree rule + infra/flagged
seeds) runs before union-find, enforced by signature. Every cluster carries its
evidence edges.
**Oracle:** committed known wallet-pair fixtures resolve; structural test bounds
max cluster size (no giant component).

### P8 — T1.2 circular-collateral backtest (L, gated — study, not engine)
`backtest_circular` bin over the Stream/xUSD window with one-time captured
external data (DEX depth, oracle-vs-market divergence, backing traces). No
motif, finding, or feed column ships from this phase; the output is a written
signal-efficacy result that scopes (or kills) the production build. Only
sub-signals that demonstrably fire pre-collapse graduate.

### P9 — T2.3 funding provenance (S/M)
`wallet/src/provenance.rs`: aggregate per-tx `flash_loan_provider` /
`bridge_contract` + P7 funding edges into a wallet provenance profile
(bridge/mixer-funded flags, funder cluster, days-from-funding-to-first-borrow)
→ feed columns → findings inputs (materiality-guarded).
**Oracle:** flags never fire without a citable funding edge.

### P10 — L3 amplifiers (no work)
Similarity / peer-scoped anomaly / survival modeling stay gated until P7
clusters + P8 labels give a dense enough label base that amplification doesn't
amplify sparsity. Revisit after P9 with a coverage measurement.

---

## Explicitly deferred

- **IRM interest-accrual replication** — touch-block sampling with `fresh|stale`
  tags suffices until a detector demonstrably needs mid-gap health.
- **Rebasing / fee-on-transfer modeling** — detection + `DriftCause` attribution
  already keeps reconciliation honest; modeling is its own correctness project.
- **Pre-window lot basis** — unsolvable without full-history replay; stays an
  honest coverage line item.
- **T1.2 productionization** — gated on the P8 backtest by design.
- **Non-Morpho protocols** — the trait seams (`MorphoState`, `DiscoveryTruth`,
  `BalanceTruth`, `ChainProvider`) are the extension points; widen on demand,
  never speculatively.
