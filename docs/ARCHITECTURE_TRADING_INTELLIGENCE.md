# Trading Intelligence Engine — Architecture

**Status:** Proposal / architecture of record candidate
**Scope:** Base · Uniswap · major Base protocols
**Relationship to ParaLens:** ParaLens is an internal dependency, not the product
**Date:** 2026-07-26

---

## 0. Executive summary

### The one-sentence architecture

> ParaLens turns a **transaction** into an immutable typed **fact**. The Trading Intelligence Engine (TIE) turns **streams of facts plus market state** into **decisions**. The seam between them is a versioned fact schema, not a function call.

### What I found in the codebase

I read the workspace before designing. Concrete, verified findings:

| Finding | Evidence | Severity for TIE |
|---|---|---|
| Registry is Ethereum-only in practice | 111 `chain_id: 1` entries vs **6** `chain_id: 8453` in `ethereum_v1.yaml` | **Blocker** |
| `lanes_equivalent` hardcodes chain 1 | `l3_structure/primitives.rs:26-27` builds ETH/WETH lanes with literal `1` | **Blocker** — closed-cycle detection silently dead on Base |
| Corpus does not cover the target surface | 13 fixtures: 10 Morpho lending, **1** swap, **1** Base | **Blocker** |
| No cost-basis engine exists anywhere | grep for FIFO/cost_basis returns only *refusal* reasons | Greenfield (expected) |
| The intelligence record is a CSV row | `WalletClassifyRowV4`: 94 fields, **77 typed `String`**, 19 of them numeric | **High** — unusable as an ML feature record |
| Feature computation is fused to rendering | `wallet_intel.rs` (1,944 lines) computes features *and* emits JSON/MD/CSV/HTML/LLM-prompt | **High** |
| Core carries phantom heavyweight deps | `paralens-core` declares `axum`, `tower-http`, `ratatui`, `crossterm`, `arboard`, `comfy-table`, `sqlx` — **zero** are referenced in `crates/core/src/` | Medium — build time, dep surface |
| Protocol-specific bulge at core top level | `morpho.rs`, 1,081 lines, `pub mod` in `lib.rs` | Medium |
| Only in-memory trace caching | `reconstruction/cache/memory.rs`, 92 lines; no persistent trace store | **High** — RPC cost |

Good news, and it matters: **the workspace builds clean with zero warnings**, the `ChainProvider` seam is genuinely narrow (4 methods), the L0-is-the-only-RPC-boundary rule holds, and the **refusal model** (`EconomicRefusal`, `PriceFailure`, `DiscoveryTruth`) is the best idea in the codebase. The architecture below propagates that idea everywhere rather than replacing it.

### The three decisions that matter most

1. **Do not extend ParaLens into a trading system.** ParaLens answers *"what happened in this transaction?"* — per-tx, stateless, deep. TIE answers *"what is happening to this market over time?"* — cross-tx, stateful, wide. Orthogonal axes. Fusing them produces a system that is bad at both.
2. **Compute PnL from balance deltas, not from swap legs.** The TVFG already yields per-address per-lane net deltas. Deltas are automatically correct under partial fills, multi-hop routing, bundling, and internal transfers — the exact cases that break leg-based accounting. Then *reconcile against on-chain balances* and refuse when they disagree.
3. **Make point-in-time correctness a type-level property, not a convention.** Look-ahead bias is the failure mode that silently invalidates every backtest. It must be impossible to express, not merely discouraged.

---

## 1. High-level system architecture

```mermaid
flowchart TB
  subgraph chain["Chain & Market Sources"]
    hs[HyperSync<br/>bulk logs/txs]
    rpc[Trace RPC<br/>debug_traceTransaction]
    mkt[Market data<br/>pools, reserves, prices]
  end

  subgraph pl["ParaLens — Transaction Intelligence (per-tx, stateless)"]
    l0[L0 Reconstruction]
    l15[L1-L5 Classification<br/>pure, no IO]
    l6[L6 Tx-local Economics]
    fact[(TxFact<br/>typed · versioned · immutable)]
    l0 --> l15 --> l6 --> fact
  end

  subgraph tie["Trading Intelligence Engine — cross-tx, stateful"]
    pos[Position & PnL Ledger<br/>lot-level]
    ms[Market State Engine<br/>pool/liquidity/price series]
    feat[Feature Store<br/>point-in-time]
    lab[Outcome Labeler<br/>forward returns, rugs]
    res[Research Lab<br/>hypothesis testing]
    mod[Models<br/>probability distributions]
    dec[Decision Engine<br/>BUY/WAIT/SELL/SKIP]
    port[Portfolio & Risk]
  end

  hs --> l0
  rpc --> l0
  mkt --> ms
  fact --> pos
  fact --> feat
  ms --> feat
  pos --> feat
  feat --> lab
  feat --> res
  lab --> res
  res --> mod
  mod --> dec
  ms --> dec
  dec --> port
  port -.outcomes.-> lab
```

### The five architectural laws

| # | Law | Enforced by |
|---|---|---|
| **L1** | ParaLens never knows a trading strategy exists | Crate graph — no TIE crate is a dependency of any ParaLens crate |
| **L2** | All RPC happens at L0 and the Market Ingest boundary. Nowhere else. | `ChainProvider` trait; pure-function signatures above it |
| **L3** | Every derived number is either exact, or a typed refusal. Never a guess. | `Refusal` types returned in-band, already the house style |
| **L4** | Every feature is a function of `(entity, block)` over data `≤ block` | `AsOf<T>` type + leak tests |
| **L5** | Facts are immutable and content-addressed; state is rebuildable from facts | Append-only fact store; no in-place mutation |

**L5 is the one that buys the most.** If state is always rebuildable from immutable facts, then a classifier bug is fixed by bumping `classifier_version` and replaying — not by a migration. At millions of transactions that is the difference between a correctable system and a disposable one.

---

## 2. Crate decomposition

### 2.1 Current state

```
crates/core    29,680 LOC   ← everything: L0-L6 + registry + pricing + storage + presentation
crates/wallet   4,905 LOC
apps/cli        3,714 LOC   ← 1,510 fetch_wallet + 1,525 TUI = app logic in binaries
apps/server       379 LOC
```

`crates/core` is a 29.7K-LOC crate that owns reconstruction, classification, a registry, an RPC-calling pricing engine, an object-store-backed datastore, and HTML/CSV presentation. That is six responsibilities. It compiles clean, but it cannot be reused selectively: a consumer that wants only classification still pulls `parquet`, `arrow`, `object_store`, and `hypersync-client`.

### 2.2 Target decomposition

Split criteria — a new crate must satisfy **at least two**: (a) independently reusable across products, (b) independently testable without IO, (c) meaningfully different dependency set, (d) plausibly a different owner later.

#### ParaLens crates

| Crate | Responsibility | Public API (essence) | Depends on | Why separate |
|---|---|---|---|---|
| **`paralens-primitives`** | Value types only: `ChainId`, `AssetId`, `LaneId`, `Address`, `FixedPoint`, `BlockRef` | type definitions + conversions | `alloy-primitives`, `serde` | (a)(b)(c) Everything depends on it; must stay dependency-free so it never causes a cycle |
| **`paralens-provider`** | RPC abstraction + implementations | `trait ChainProvider`, `Hypersync/Chainnodes/Fixture/Cached` impls | primitives, `reqwest`, `hypersync-client` | (a)(c) The only IO boundary. Isolating it makes every layer above testable offline |
| **`paralens-registry`** | Protocol/asset/contract semantics, chain-agnostic | `trait RegistryResolver`, loader, snapshot id | primitives, `serde_yaml` | (a)(b)(d) Pure data + lookup. Will be maintained per-chain by a different person than the engine |
| **`paralens-engine`** | **L1–L5. Pure classification. No IO, no pricing.** | `classify(Evidence) -> Classification` | primitives, registry | (a)(b) The crown jewel. Purity is the property that makes the corpus possible — protect it with a dependency wall |
| **`paralens-pricing`** | Price snapshot construction (oracles, DEX reads) | `build_snapshot(chain, block, assets) -> PriceSnapshot` | primitives, provider, registry | (a)(c) Does RPC; must not contaminate the engine. TIE needs this standalone |
| **`paralens-economics`** | L6: priced deltas, tx-local PnL, refusals | `economics(TVFG, Classification, PriceSnapshot)` | primitives, engine | (b) Pure *given* a snapshot — that separation is already correct in the code, just not in the crate graph |
| **`paralens-facts`** | **The contract**: `TxFact` schema + versioning + codec | `struct TxFact`, `TX_FACT_SCHEMA_VERSION`, parquet codec | primitives, `serde` | (a)(d) The single most important crate for TIE. Changes here are breaking changes; they deserve their own version and review |
| **`paralens-store`** | Blob/parquet/object-store persistence | `trait DataStore`, `FactStore` | primitives, facts, `object_store`, `parquet`, `arrow` | (c) Heavy deps quarantined here |
| **`paralens-wallet`** | Wallet aggregation over facts | `build_wallet_intel(facts) -> WalletIntel` | facts, primitives | (a) exists already |
| **`paralens-render`** | **All** presentation: CSV/JSON/MD/HTML | `render_*(report) -> String` | facts, wallet | (b)(c) Extracted from `wallet_intel.rs` and core `presentation/`. Rendering must never be a dependency of computation |

#### Trading Intelligence Engine crates

| Crate | Responsibility | Public API (essence) | Depends on | Why separate |
|---|---|---|---|---|
| **`ti-marketstate`** | Pool/liquidity/price time-series; token & deployer registries | `state_at(token, block) -> MarketState` | paralens-facts, paralens-primitives | (b)(d) The "other half" of reality that ParaLens deliberately does not model |
| **`ti-position`** | **Lot-level inventory & PnL ledger** | `apply(fact) -> LedgerDelta`, `pnl_at(block)` | facts, primitives | (a)(b) Correctness-critical, purely functional over facts, must be fuzz/property-tested in isolation |
| **`ti-features`** | Point-in-time feature extraction | `features(entity, AsOf<Block>) -> FeatureVector` | facts, marketstate, position | (b)(d) The research surface. Highest churn — isolate so churn doesn't destabilize the ledger |
| **`ti-labels`** | Outcome labeling: forward returns, rug/death detection | `label(token, from, horizon) -> Outcome` | marketstate | (b) Labels legitimately read the future; quarantining them keeps that legitimacy auditable |
| **`ti-research`** | Hypothesis testing, cross-validation, backtest harness | `backtest(strategy, window) -> Report` | features, labels, marketstate | (d) Notebook-adjacent, fast-moving |
| **`ti-strategy`** | Strategy definitions; signal generation | `trait Strategy { fn signal(&self, FeatureVector) -> Signal }` | features | (a)(d) Strategies are pluggable by definition |
| **`ti-decision`** | Signal → `BUY/WAIT/SELL/SKIP` + evidence + exit conditions | `decide(Signal, Portfolio, MarketState) -> Decision` | strategy, portfolio, marketstate | (b) The product's actual output type |
| **`ti-portfolio`** | Sizing, exposure, correlation, risk limits | `size(Decision, Portfolio) -> Allocation` | position, marketstate | (b)(d) |
| **`ti-replay`** | Deterministic point-in-time replay; look-ahead guard | `replay(window, |AsOf<Block>| -> Decision)` | all TIE compute crates | (b) The single mechanism that makes backtests trustworthy |
| **`ti-app`** | Binaries, config, orchestration, CLI/service | — | everything | Apps own wiring; libraries own logic |

**On crate count.** Twenty-one crates for a solo developer is a real cost. The mitigation is *sequencing*, not fewer boundaries: §13 introduces them in five phases, and Phase 1 splits only four. A boundary is cheap to introduce early and expensive to introduce late, but only if you introduce it when the code on both sides already exists. Do not create empty crates in anticipation.

---

## 3. Dependency graph

```mermaid
flowchart BT
  prim[paralens-primitives]
  prov[paralens-provider]
  reg[paralens-registry]
  eng[paralens-engine<br/>L1-L5 PURE]
  pric[paralens-pricing]
  econ[paralens-economics]
  fact[paralens-facts]
  store[paralens-store]
  wal[paralens-wallet]
  rend[paralens-render]

  prov --> prim
  reg --> prim
  eng --> prim
  eng --> reg
  pric --> prov
  pric --> reg
  econ --> eng
  fact --> prim
  store --> fact
  wal --> fact
  rend --> wal
  rend --> fact

  ms[ti-marketstate] --> fact
  pos[ti-position] --> fact
  feat[ti-features] --> pos
  feat --> ms
  lab[ti-labels] --> ms
  resr[ti-research] --> feat
  resr --> lab
  strat[ti-strategy] --> feat
  dec[ti-decision] --> strat
  dec --> port
  port[ti-portfolio] --> pos
  rep[ti-replay] --> dec
  rep --> resr
  app[ti-app] --> rep
  app --> store

  style eng fill:#1a4d2e,color:#fff
  style fact fill:#4d3319,color:#fff
  style pos fill:#4d1a1a,color:#fff
```

**Invariants the graph must enforce (CI-checkable with `cargo-deny` / a graph test):**

- `paralens-engine` must **not** depend on `paralens-provider`, `paralens-pricing`, or `paralens-store`. Purity wall.
- No `paralens-*` crate may depend on any `ti-*` crate. Product wall.
- `paralens-facts` may depend only on `paralens-primitives`. Contract wall — a fat contract crate becomes a god crate.
- `ti-labels` is the **only** crate permitted to read data forward of the evaluation block. Look-ahead wall.

That last one is worth stating in code, not just prose. See §10.4.

---

## 4. Data flow

### 4.1 Ingestion → Fact (the ParaLens path)

```mermaid
sequenceDiagram
  participant HS as HyperSync
  participant T as Trace RPC
  participant L0 as L0 Reconstruction
  participant E as L1-L5 Engine (pure)
  participant P as Pricing
  participant L6 as L6 Economics
  participant F as Fact Store

  HS->>L0: blocks, txs, logs (bulk, cheap)
  L0->>L0: Tier 0 — attempt log-only reconstruction
  alt Tier 0 sufficient (≈ most DEX activity)
    L0->>E: Evidence
  else needs internal value / complex routing
    L0->>T: debug_traceTransaction (expensive)
    T-->>L0: trace
    L0->>E: Evidence
  end
  E->>E: TVFG → scopes → motifs → intent (no IO)
  P-->>L6: PriceSnapshot (one per block window, reused)
  E->>L6: Classification + TVFG
  L6->>F: TxFact (immutable, content-addressed)
```

The `alt` branch is the RPC-cost lever. See §8.

### 4.2 Fact → Decision (the TIE path)

```mermaid
flowchart LR
  F[(TxFact stream<br/>ordered by block)] --> POS[Position Ledger<br/>fold: lots in/out]
  F --> MS[Market State<br/>fold: reserves, holders, LP]
  POS --> FS[(Feature Store<br/>as-of indexed)]
  MS --> FS
  F --> FS
  FS --> LAB[Labeler<br/>reads FORWARD]
  FS --> M[Models]
  LAB --> M
  M --> D{Decision Engine}
  MS --> D
  D --> OUT[["BUY 4% · conf 89%<br/>evidence · exits · downside"]]
  OUT --> PORT[Portfolio]
  PORT -.realized outcome.-> LAB
```

Both the Position Ledger and Market State are **left folds over an ordered fact stream**. That is a deliberate choice: a fold is replayable, testable at any prefix, and inherently point-in-time correct. Anything that cannot be expressed as a fold over facts is a design smell.

---

## 5. Separation of responsibilities

The decision rule, applied consistently:

> **If it is true about a transaction regardless of who is trading or why → ParaLens.**
> **If it requires knowing your position, your capital, or the future → TIE.**

| Concern | Home | Reasoning |
|---|---|---|
| Trace normalization, movement extraction | ParaLens L0 | Property of the tx |
| TVFG, scopes, motifs, intent | ParaLens L1–L5 | Property of the tx |
| Actor election / attribution | ParaLens L3 | Property of the tx |
| Block-pinned asset prices | ParaLens pricing | Property of (asset, block) |
| Tx-local net deltas, gas, atomic closed-cycle PnL | ParaLens L6 | Derivable within one tx |
| **Cost basis, lot tracking, realized/unrealized PnL** | **TIE** | Requires history *and* an accounting policy choice |
| Pool reserve time-series, liquidity depth | TIE marketstate | Cross-tx state |
| Holder distribution evolution | TIE marketstate | Cross-tx state |
| Wallet archetype (sniper/whale/insider) | ParaLens wallet | Property of an address's history — reusable beyond trading |
| Deployer reputation | TIE marketstate | Requires outcome labels, which are trading-specific |
| Feature vectors | TIE features | Research-specific shape |
| Forward returns, rug labels | TIE labels | Reads the future |
| BUY/WAIT/SELL/SKIP | TIE decision | Requires capital & risk context |

**Two judgment calls worth defending:**

*Wallet archetypes stay in ParaLens.* They are a function of an address's transaction history alone, with no capital or forward-looking input. They are also the most reusable asset in the system — compliance, analytics, and the API all want them. Moving them to TIE would force TIE to be a dependency of the API.

*Deployer reputation moves to TIE.* It sounds symmetric with wallet archetypes, but it is not: "reputation" here means *did their tokens succeed*, which is an outcome label. It reads the future. It belongs behind the look-ahead wall.

---

## 6. Refactoring roadmap for ParaLens

Ordered by (unblocks-TIE × risk-reduction) ÷ effort. Every step preserves the existing rule: **the corpus only grows**, and each step lands its own fixtures.

### R1 — Delete phantom dependencies *(1 hour, zero risk)*

`crates/core/Cargo.toml` declares `axum`, `tower-http`, `ratatui`, `crossterm`, `arboard`, `comfy-table`, `sqlx`. I verified by grep across `crates/core/src/`: **none are referenced**. `sqlx` (with postgres + migrate) is not referenced anywhere in the workspace source at all.

Remove all seven. Move `axum`/`tower-http` to `apps/server`, TUI deps to `apps/cli` (already declared there).

Do this first because it is free, and because it shrinks the surface every later step must reason about.

### R2 — Fix the Base correctness blockers *(days, high value)*

**R2a — De-hardcode chain 1 in L3.** `l3_structure/primitives.rs:26-27`:

```rust
let native_lane = asset_lane_id(1, &AssetId::NativeEth);
let weth_lane = asset_lane_id(1, &AssetId::Erc20(CANONICAL_WETH_MAINNET));
```

On Base (8453) this comparison can never match, so ETH/WETH equivalence never fires, so closed-value-flow cycles do not close, so arbitrage and realized-PnL detection are silently degraded on the exact chain v1 targets. Thread `chain_id` through `lanes_equivalent` and source the wrapped-native address from the registry.

The same pattern exists in `analysis.rs:142` and `movements/v4.rs` (`CANONICAL_WETH_MAINNET`). Introduce `registry.wrapped_native(chain_id)` and route all three through it.

**R2b — Build the Base registry.** 6 entries today. v1 needs, at minimum: Uniswap V2/V3/V4 factories + routers + Universal Router, Aerodrome, WETH, USDC, Permit2, and the canonical Base bridge. Registry entries are data, not code — this is high-value, low-risk work that can proceed in parallel with everything else.

**R2c — Corpus fixtures for the target surface.** Today: 1 swap fixture, 1 Base fixture. Target for Phase 1: **≥ 30 Base fixtures** covering V2 swap, V3 swap, V4 swap, Universal Router, multi-hop, split routes, LP mint/burn, fee collection, sandwiched swaps, fee-on-transfer tokens, and failed swaps.

This is not optional polish. The corpus is the only thing standing between a classifier change and a silently corrupted research dataset.

### R3 — Introduce `TxFact`: the typed contract *(the highest-leverage refactor)*

`WalletClassifyRowV4` — 94 fields, 77 `String`, 19 of which hold numbers (`unique_tokens_count`, `gas_used`, `structural_profit_native`, `registry_coverage_pct`, …) — is a CSV row that grew into the system's intelligence carrier. Feeding it to a feature pipeline means re-parsing 19 numeric fields per transaction, with no schema guarantee and no way to represent "absent" distinctly from `""`.

Define `paralens-facts::TxFact` with real types:

```rust
pub struct TxFact {
    pub schema_version: u32,
    pub classifier_version: u32,
    pub registry_snapshot_id: SnapshotId,
    pub price_snapshot_id: Option<SnapshotId>,

    pub id: TxId,                       // chain_id + tx_hash
    pub block: BlockRef,                // number + timestamp
    pub outcome: ExecutionOutcome,

    pub intent: IntentKind,             // enum, not String
    pub intent_status: ProofStatus,
    pub confidence: Confidence,
    pub motifs: Vec<MotifRef>,

    pub signer: Address,
    pub actor: Option<Address>,
    pub counterparties: Vec<Address>,

    pub deltas: Vec<InventoryDelta>,    // I256 quantities — the PnL input
    pub gas: GasFacts,                  // U256
    pub valuation: ValuationFacts,      // priced/unpriced counts + refusals
    pub structure: StructureFacts,      // frame_count: u32, tvfg_edges: u32, ...
    pub refusals: Vec<Refusal>,         // typed, not Vec<String>
}
```

Rules: no `String` where an enum or number exists; `Option<T>` for absent, never sentinel strings; every numeric keeps chain-native precision (`U256`/`I256`), formatting happens only in `paralens-render`.

`WalletClassifyRowV4` then becomes what it always should have been: a *projection* of `TxFact` for CSV output, living in `paralens-render`.

Version `TxFact` from day one and record `classifier_version` on every row — the code already has this instinct (`CLASSIFIER_VERSION` in `classify.rs`); make it a first-class part of the fact.

### R4 — Split computation from rendering *(unblocks feature pipeline)*

`wallet_intel.rs` is 1,944 lines that compute `observation_window`, `wallet_kpis`, `temporal_analysis`, `detect_bursts`, `mev_signals`, `activity_episodes` — and *also* emit `render_intel_json`, `render_intel_brief_md`, `render_episodes_csv`, `render_ai_analyst_prompt`, `render_analytics_html`.

Split at the seam that already exists in the file:
- computation (`fn wallet_kpis`, `fn mev_signals`, …) → `paralens-wallet::intel`, returning typed structs
- all five `render_*` → `paralens-render`

The computation half is precisely what `ti-features` wants to reuse. Today it cannot, because reusing it means linking HTML templating into the research pipeline.

### R5 — Carve the engine purity wall *(enables everything after)*

Extract in this order — each step is mechanical once the prior lands:

1. `paralens-primitives` (leaf, no risk)
2. `paralens-registry` (already cohesive under `src/registry/`)
3. `paralens-provider` (already cohesive under `reconstruction/ingestion/` + `trace_rpc/`)
4. `paralens-engine` — L1–L5, **and then assert it does not link `reqwest`, `object_store`, or `hypersync-client`**

Step 4's assertion is the deliverable. If `paralens-engine` compiles without any IO crate in its tree, the offline-corpus property is guaranteed by the build rather than by discipline.

### R6 — Relocate `morpho.rs` *(cleanup)*

1,081 lines of Morpho-specific decoding sits as a top-level `pub mod` in the core lib, and `analysis.rs` calls `extract_morpho_actions` unconditionally on every transaction on every chain. This is a protocol plugin wearing a core module's clothes.

Move to `paralens-registry::protocols::morpho` behind a `ProtocolProjection` trait, so Uniswap/Aerodrome projections for Base can be added the same way instead of accreting more top-level modules. Given v1 is Base + Uniswap, Morpho projection should also become feature-gated or lazily dispatched on registry match — right now every Base swap pays for Morpho topic matching.

### R7 — Decompose `analysis.rs` *(cleanup, do last)*

`analyze_transaction` has accreted inline responsibilities: ~60 lines of Uniswap V4 settlement-deduplication, ~40 lines of behavioral-signal extraction, plus Morpho extraction. Each is a distinct concern that will need per-chain variation.

Extract to: `l0::postprocess::v4_settlement`, `behavioral::extract_signals`, `protocols::project`. Target: `analyze_transaction` reads as a linear L0→L6 pipeline with no protocol names in it.

### Roadmap summary

| Step | Effort | Risk | Unblocks |
|---|---|---|---|
| R1 phantom deps | 1h | none | build hygiene |
| R2a chain hardcodes | 1–2d | low | **Base correctness** |
| R2b Base registry | 1–2wk | low | **Base coverage** |
| R2c Base/swap fixtures | ongoing | none | **trustworthy data** |
| R3 `TxFact` | 1–2wk | medium | **all of TIE** |
| R4 compute/render split | 1wk | low | feature pipeline |
| R5 crate split | 2–3wk | medium | purity guarantee |
| R6 morpho relocation | 3d | low | protocol extensibility |
| R7 analysis.rs | 3d | low | maintainability |

---

## 7. Trading Intelligence Engine architecture

### 7.1 Layering

```
T0  Ingest        blocks, facts, market data → append-only stores
T1  State         position ledger · market state   (folds over facts)
T2  Features      point-in-time feature vectors
T3  Labels        forward outcomes                  (look-ahead wall)
T4  Research      hypothesis tests · model fitting · backtests
T5  Models        calibrated probability distributions
T6  Decision      BUY/WAIT/SELL/SKIP + evidence + exits
T7  Portfolio     sizing · exposure · risk limits
T8  Execution     paper trading first; live is a later, separate decision
```

### 7.2 The decision object

The product's output is not a score. It is an auditable artifact:

```rust
pub struct Decision {
    pub action: Action,                      // Buy | Wait | Sell | Skip
    pub subject: TokenRef,
    pub as_of: BlockRef,                     // decision is pinned to a block

    pub confidence: Probability,             // calibrated, not a raw model score
    pub distribution: OutcomeDistribution,   // P(2x), P(5x), P(10x), P(rug)
    pub expected_upside: Money,
    pub expected_downside: Money,            // stated explicitly, never implied
    pub expected_holding_period: Duration,
    pub suggested_allocation: Fraction,

    pub evidence: Vec<Evidence>,             // each: feature, value, historical support
    pub comparables: ComparableSet,          // "2,847 similar tokens" — with the query that found them
    pub exit_conditions: Vec<ExitCondition>, // evaluated continuously after entry
    pub refusals: Vec<Refusal>,              // why parts could not be computed
    pub model_version: ModelVersion,
    pub feature_snapshot_id: SnapshotId,     // exact reproducibility
}
```

Two properties are non-negotiable:

**Reproducibility.** `(model_version, feature_snapshot_id, as_of)` must reproduce the decision byte-for-byte. Without this, the Learning Engine cannot attribute a loss to a model, a feature, or a data bug.

**Refusals survive to the top.** If a token's liquidity could not be priced, the decision says so. A `SKIP` with reason *"insufficient data"* is a materially different product from a `SKIP` with reason *"deployer has 6 prior rugs"*, and conflating them destroys the learning loop.

### 7.3 Comparables — the mechanism behind the vision doc

`TRADING_INTEL.md` promises *"2,847 similar tokens · reached 2× 84%"*. That requires:

1. A **launch database**: every token launch on Base with its full feature timeline.
2. A **similarity metric** over point-in-time feature vectors, restricted to the milestone bucket the candidate currently occupies (compare at like-for-like market cap, never across).
3. **Survivorship-safe** cohorts: the cohort must include tokens that died. This is the most common way this exact analysis becomes a lie — dead tokens stop appearing in APIs, so naive collection silently filters them out.
4. **Sample-size gating**: below a minimum cohort size, refuse rather than report a percentage.

Item 3 deserves emphasis. Collect launches *forward* from the block stream (every `PairCreated`/`PoolCreated` event), never *backward* from a "top tokens" list. Forward collection is survivorship-safe by construction; backward collection cannot be repaired.

### 7.4 Learning loop

```mermaid
flowchart LR
  D[Decision] --> E[Execution / Paper]
  E --> O[Realized Outcome]
  O --> A[Attribution:<br/>which features carried signal?]
  A --> C[Calibration:<br/>did 89% mean 89%?]
  C --> M[Model retrain]
  M --> D
  A --> R[Research backlog]
```

Calibration is the check most systems skip. Track predicted-vs-realized frequency in buckets; if decisions labeled 80–90% confidence resolve favorably 55% of the time, the model is not *slightly* wrong — its confidence output is meaningless, and position sizing built on it is unsound.

---

## 8. RPC optimization strategy

### 8.1 Cost model

Measured from the code: the expensive operations are `debug_traceTransaction` (one per analyzed tx) and pricing (`economic_valuation.rs` contains **12 distinct `eth_call` sites** — decimals, reserves, observe, liquidity, latestRoundData, balanceOf — per snapshot build).

At target scale the naive cost is:

```
cost ≈ N_tx × (trace + 12 eth_call) + N_block × block_fetch
```

Every strategy below attacks one of those terms.

### 8.2 The escalation ladder — the biggest single win

Most DEX activity does not need a trace. A Uniswap V2/V3 swap is fully determined by its `Swap` event plus the `Transfer` events in the same receipt — both available in bulk from HyperSync at negligible marginal cost.

```rust
pub enum ReconstructionTier {
    Tier0LogsOnly,        // HyperSync logs+receipts. No trace.
    Tier1Trace,           // + debug_traceTransaction
    Tier2Prestate,        // + prestateTracer (FOT/rebasing ground truth)
}
```

**Escalation policy — escalate only on a typed trigger, never speculatively:**

| Trigger | Escalate to |
|---|---|
| Tx has non-zero `value` and `to` is a contract (internal ETH possible) | Tier 1 |
| Classification returns `UnknownComplexFlow` | Tier 1 |
| Any TVFG lane-conservation invariant fails | Tier 1 |
| Registry marks a touched asset fee-on-transfer or rebasing | Tier 2 |
| Actor ≠ signer and attribution confidence is low | Tier 1 |
| Otherwise | stay Tier 0 |

The infrastructure for this already exists: `ChainProvider::fetch_prestate_diff` already returns `Ok(None)` for HyperSync-backed providers, and `analysis.rs` already threads `balance_diff: Option<_>`. The ladder formalizes what the code is half-doing.

Critically, **the invariant checks are the safety net**. `debug_assert_invariants` already validates lane conservation, actor-delta consistency, and motif-edge uniqueness. Promote these from `tracing::warn!` to escalation triggers, and Tier 0 becomes safe: if log-only reconstruction is wrong, conservation fails, and the system fetches the trace. Cheap path by default, correct path on demand.

### 8.3 Content-addressed artifact cache

Traces for finalized blocks are **immutable**. Cache them forever, keyed by `(chain_id, tx_hash)`. Current caching is `MemoryTraceCache` (92 lines, in-process, lost on restart) — every re-run re-pays for every trace.

Layer a persistent cache into `paralens-store` behind the existing `TraceCache` trait, backed by the `object_store` + parquet machinery already present in `datastore/`. Same for `TxFact` itself: keyed by `(tx_hash, classifier_version, registry_snapshot_id)`, so re-classification after an engine fix invalidates precisely the affected facts and nothing else.

Rule: **never make the same RPC call twice in the lifetime of the project.**

### 8.4 Batch and amortize

| Technique | Applied to | Effect |
|---|---|---|
| **Multicall3 aggregation** | The 12 `eth_call` sites in pricing | 12 round-trips → 1 |
| **Snapshot reuse across a block window** | `AnalyzeOptions::price_snapshot` | Already implemented — the docstring explicitly describes pricing a window once and reusing it. Make it the *default* path, not an opt-in |
| **Reserves from events** | Pool state | Reconstruct V2 reserves from `Sync` events and V3 state from `Swap`/`Mint`/`Burn` deltas instead of polling `getReserves()`. Turns O(pools × blocks) calls into zero |
| **Incremental fact backfill** | Historical loading | Watermark per (chain, block); resume, never restart |
| **Bloom pre-filter** | Log scanning | Skip blocks whose logs bloom cannot contain tracked addresses |

The event-sourced pool state is worth calling out: it converts market-state maintenance from a polling problem into a fold over data already being ingested for other reasons. It is also strictly more accurate — you get every intra-block state, not a per-block sample.

### 8.5 Target

| Path | Before | After |
|---|---|---|
| Swap classification | 1 trace + 12 calls | 0 RPC (logs, already bulk-fetched) |
| Price snapshot | 12 calls / tx | 1 multicall / block window |
| Re-analysis after engine fix | full re-fetch | 0 RPC (cached artifacts) |
| Pool state tracking | polling | 0 RPC (event fold) |

Expected steady-state reduction: **>95%** of current per-transaction RPC, with escalation preserving correctness where it actually matters.

---

## 9. PnL engine design

The stated goal is *near-100% accurate realized and unrealized PnL for supported protocols*. That is achievable — but only if the design is explicit about where exactness ends. This section is deliberately blunt about that boundary.

### 9.1 Foundational decision: deltas, not legs

**Leg-based accounting** reads swap events and records "sold X, bought Y". It breaks on partial fills, split routes, multi-hop (double-counts intermediate hops), bundles, rebates, and internal transfers.

**Delta-based accounting** reads the subject's *net inventory change per asset over the whole transaction*. It is immune to all of those, because routing structure cancels out. Intermediate hops net to zero by construction; only endpoints survive.

ParaLens already produces exactly this — TVFG per-address per-lane deltas, surfaced as `inventory_deltas` in `TxReport`. **This is the correct PnL input and it already exists.** The PnL engine should consume `TxFact.deltas` and never look at motifs for accounting purposes. (Motifs are still used for *classification* — to decide whether a delta is a trade, a fee, a reward, or a transfer.)

### 9.2 Lot ledger

```rust
pub struct Lot {
    pub id: LotId,
    pub asset: LaneId,
    pub quantity: U256,            // remaining, chain-native precision
    pub cost_basis_usd: Option<Money>,   // None ⇒ unpriced acquisition
    pub acquired: BlockRef,
    pub source: AcquisitionSource, // Swap | Transfer | LpWithdraw | Reward | Airdrop | Mint
    pub origin_tx: TxId,
}

pub enum DisposalPolicy { Fifo, Lifo, Hifo, WeightedAverage, SpecificId }
```

Ledger update is a fold: `apply(&mut Ledger, &TxFact) -> Vec<LedgerEvent>`.

- Positive delta → open a lot. Basis = `quantity × price_at_block`, or `None` if unpriced.
- Negative delta → consume lots per policy; each consumption emits a `RealizedPnl` event = `proceeds − consumed_basis`.
- Gas → a cost event, attributed per the existing `GasAttribution` policy (`TxSigner` / `EconomicActor` / `ReportOnly`) already implemented in `analysis.rs`.

Default `Fifo`, but the policy must be a parameter — the same trade history yields materially different realized PnL under FIFO vs HIFO, and research must be able to hold the policy constant while varying strategy.

### 9.3 Correctness by scenario

This is the honest map. **Exact** = deterministic from on-chain data. **Approximate** = requires a modeling choice. **Refuse** = no defensible number exists.

| Scenario | Status | Method / why |
|---|---|---|
| Simple swap | **Exact** | Net deltas + block price |
| Multi-hop swap | **Exact** | Intermediates cancel in net deltas |
| Split route / partial fill | **Exact** | Same — deltas are aggregate |
| Bundled tx (several actions) | **Exact** | Per-asset net delta is still well-defined |
| Flash loan | **Exact** | Borrow+repay net to zero; only the profit leg survives |
| Internal ETH transfers | **Exact** *at Tier 1* | Requires trace; Tier 0 misses them → escalation trigger |
| Gas cost | **Exact** | `gas_used × effective_price`, already computed |
| Wrapped tokens (WETH ⇄ ETH) | **Exact** | Identity wrap — must **not** create a taxable disposal. Requires the R2a chain fix to work on Base |
| Token transfer in/out of wallet | **Exact quantity, ambiguous basis** | Quantity known; basis depends on whether the counterparty wallet is yours. Needs an explicit wallet-set config |
| Staking deposit/withdraw | **Exact** | Position transfer, not disposal |
| Lending deposit/withdraw | **Exact** | Same |
| **Fee-on-transfer tokens** | **Exact only at Tier 2** | Transfer amount ≠ received amount. The code already refuses here (`append_balance_diff_refusals`) — correct behavior, keep it |
| **Rebasing tokens** (stETH-like) | **Approximate** | Balance changes with no transfer event. Requires periodic `balanceOf` reconciliation; the rebase must be booked as income, not price appreciation |
| **LP positions** | **Approximate** | Value = f(reserves, price, fees). Decomposing into price PnL vs fee income vs impermanent loss requires a modeling convention. Choose one, document it, apply it consistently |
| **Protocol rewards / airdrops** | **Approximate** | Zero-basis vs fair-market-value-at-receipt is a policy choice, not a fact |
| **Unpriced tokens** | **Refuse** | No liquid pool ⇒ no defensible USD. Emit `Refusal`, never zero. Zero is a lie that compounds |
| **Wash / self-trading** | **Refuse or flag** | Round-trips between your own wallets are not PnL |

The claim to make publicly is therefore precise: **exact realized PnL for spot trading in priced assets** — which is the overwhelming majority of what a Base/Uniswap strategy does — **with explicit typed refusals elsewhere.** That is a stronger and more defensible claim than "100% accurate", and it matches the engine's existing philosophy.

### 9.4 Reconciliation — how "near 100%" is actually earned

Accuracy that is asserted is worthless; accuracy that is *verified against an independent oracle* is the product. The wallet crate already demonstrates this pattern with `DiscoveryTruth`, which reconciles discovered transactions against account nonce with hard equality and no tolerance. Apply the identical pattern to PnL:

```rust
pub struct BalanceTruth {
    pub asset: LaneId,
    pub ledger_quantity: U256,   // from folding TxFacts
    pub chain_quantity: U256,    // eth_getBalance / balanceOf at block N
    pub status: ReconcileStatus, // Exact | Drift { delta } | Unverifiable
}
```

Run at checkpoints (daily, or every N blocks). Any drift means a missed transfer, a mis-signed delta, or an unhandled rebase — a **bug**, surfaced immediately rather than discovered months later in a backtest.

This is one cheap `balanceOf` per asset per checkpoint. It is the highest-value RPC spend in the entire system, and the one place I would not optimize.

### 9.5 Unrealized PnL

`unrealized = Σ_lots (quantity × mark_price − cost_basis)`, where `mark_price` must be a *conservative executable* price, not a spot mid-price. For thin tokens the mid-price is fiction: marking a position at mid when exiting would cross 40% of the pool produces systematically inflated equity, which then corrupts position sizing.

Mark with a depth-adjusted price — the price achievable selling the actual position size against current reserves — and refuse to mark when depth data is unavailable. The existing pricing engine already enforces liquidity floors (`MIN_V3_QUOTE_LIQUIDITY_USD`, `MIN_V2_QUOTE_LIQUIDITY_USD`); extend that instinct from pricing to marking.

---

## 10. Feature extraction pipeline

### 10.1 The governing constraint

Every feature is a pure function `(entity, block) → value` computed **only** from data at or before `block`. Everything in this section serves that constraint.

### 10.2 Feature families

| Family | Entity | Examples | Source |
|---|---|---|---|
| **Transaction** | tx | intent kind, motif set, gas, actor≠signer, venue count, frame depth, refusal count | `TxFact` directly |
| **Wallet** | address | age, funding depth, realized win rate, median hold time, archetype, position sizing profile, protocol diversity | fold over `TxFact` + `ti-position` |
| **Token** | token | holder count/concentration (HHI, top-10 share), liquidity depth, LP lock ratio, buy/sell imbalance, unique buyers, volume/liquidity ratio | `ti-marketstate` |
| **Protocol** | protocol | TVL share, fee tier mix, pool churn | `ti-marketstate` |
| **Graph** | wallet ↔ wallet | funding-cluster membership, sybil score, circular-flow density, shared-deployer edges, centralization | fold over transfer facts |
| **Temporal** | any + window | growth rates, acceleration, volatility, burst structure, regime flags | windowed ops over the above |

Note what already exists and should be lifted rather than rewritten: `wallet_intel.rs` already computes burst clusters, MEV signals, intent sequences, activity episodes, execution fingerprints, and token-continuity analysis. After R4 splits computation from rendering, these become the first wallet-family feature extractors nearly as-is.

### 10.3 Pipeline shape

```mermaid
flowchart LR
  F[(TxFacts)] --> EX[Extractors<br/>one per family]
  MS[(Market State)] --> EX
  POS[(Position Ledger)] --> EX
  EX --> V[FeatureVector<br/>entity + block + values]
  V --> FS[(Feature Store<br/>as-of indexed, immutable)]
  FS --> TR[Training sets<br/>as-of join with labels]
  FS --> INF[Live inference]
```

Registry-driven extractors, so adding a feature is adding an implementation, not editing a pipeline:

```rust
pub trait FeatureExtractor {
    fn id(&self) -> FeatureId;
    fn version(&self) -> u32;
    fn family(&self) -> FeatureFamily;
    fn extract(&self, ctx: &AsOf<FeatureContext>) -> Result<FeatureValue, Refusal>;
}
```

Every feature value is stored with `(feature_id, feature_version, entity, block, value)`. Versioning per feature — not per pipeline — means fixing one extractor invalidates one column, not the dataset.

### 10.4 Making look-ahead bias unrepresentable

Convention is not enough here. Encode it:

```rust
pub struct AsOf<T> { block: BlockNumber, inner: T }

impl<T> AsOf<T> {
    // The ONLY accessor. Data sources behind it physically cannot
    // return rows with block > self.block.
    pub fn get(&self) -> &T { &self.inner }
    pub fn block(&self) -> BlockNumber { self.block }
}
```

`FeatureContext` holds only `AsOf`-wrapped stores whose queries are block-bounded at construction. An extractor has no API through which to observe the future.

Backed by two test classes:
1. **Leak tests** — compute features at block N over the full dataset, then over a dataset truncated at N. Values must be identical. Any difference is a leak.
2. **Determinism tests** — recomputation at the same `(entity, block, feature_version)` must be bit-identical.

Run both in CI on every feature addition. In the same spirit as *the corpus only grows*: **the leak suite only grows.**

---

## 11. Storage architecture

### 11.1 Tiering

| Tier | Content | Format | Store | Mutability |
|---|---|---|---|---|
| **L0 Raw** | blocks, txs, logs, traces | Parquet | Object store (S3/R2) | Immutable, forever |
| **L1 Facts** | `TxFact` | Parquet, partitioned `chain/date` | Object store | Immutable per `(tx, classifier_version)` |
| **L2 State** | position ledger, market state | Parquet snapshots + event log | Object store | Rebuildable from L1 |
| **L3 Features** | feature vectors | Parquet, partitioned `family/date` | Object store | Rebuildable from L1+L2 |
| **L4 Labels** | outcomes | Parquet | Object store | Rebuildable |
| **Index** | lookups, watermarks, run metadata | Rows | Postgres | Mutable |
| **Hot** | live market state, open positions | Rows | Postgres | Mutable |

The existing `DataStore` abstraction with `PARALENS_STORAGE_BACKEND=local|s3|r2|supabase` and Parquet blobs is the right foundation — extend it rather than replacing it.

### 11.2 Principles

**Immutability below, derivation above.** L0 and L1 are append-only. L2–L4 are caches of a computation. A classifier bug is fixed by bumping `classifier_version` and re-deriving — never by mutating stored rows.

**Content addressing.** Key artifacts by content hash / version tuple. `(tx_hash, classifier_version, registry_snapshot_id)` uniquely identifies a fact; the same tuple always yields the same bytes. This makes caching, invalidation, and reproducibility the same mechanism.

**Partition for the actual access pattern.** Research reads *"all facts for token T over range R"* far more than *"one tx"*. Partition by `chain/date`, sort within partition by `(token, block)`, keep Bloom filters on address columns.

**Postgres holds indexes, never facts.** At millions of transactions, columnar scan-heavy analytical queries belong in Parquet; Postgres holds watermarks, run metadata, and hot mutable state. `sqlx` is currently declared in core and used nowhere — when it returns, it should return in `paralens-store` or `ti-app`, for exactly this narrow role.

### 11.3 Scale sanity check

Base at ~5M tx/day; a `TxFact` at ~2KB uncompressed, ~400B in columnar Parquet with dictionary encoding:

```
facts:    5M × 400B  ≈   2 GB/day   ≈  730 GB/year
traces:   only escalated txs (~10%) ≈ 5-10 TB/year raw, compressible
features: 500 features × 4B × entities/block — partition aggressively, retain hot windows
```

Tractable on object storage. The trace tier dominates, which is another argument for the escalation ladder in §8.2: it is simultaneously the RPC-cost lever and the storage-cost lever.

---

## 12. Testing strategy

### 12.1 Inherit and extend "the corpus only grows"

That rule is the most valuable process asset in the repository. It generalizes directly:

| Suite | Guards | Growth rule |
|---|---|---|
| **Transaction corpus** | classification correctness | Every new tx type / every fix lands a fixture |
| **PnL corpus** | ledger correctness | Every accounting scenario lands a multi-tx fixture with hand-verified ground truth |
| **Leak suite** | point-in-time correctness | Every new feature lands a leak test |
| **Reconciliation suite** | ledger vs chain | Every drift found in production lands a fixture |
| **Backtest regression** | strategy stability | Every strategy pins expected metrics on a frozen window |

### 12.2 Immediate gap: the corpus does not cover the product

13 fixtures — 10 Morpho lending, 1 `AggregatedSwap`, 1 Base. The v1 product is **Base + Uniswap**. Essentially none of the regression surface protects the code paths v1 depends on.

Phase 1 exit criterion: **≥ 30 Base fixtures** across V2/V3/V4 swaps, Universal Router, multi-hop, split routes, LP mint/burn/collect, sandwiched swaps, fee-on-transfer tokens, and reverted swaps.

### 12.3 PnL fixture format

Multi-transaction, with independently verified ground truth:

```json
{
  "id": "base_uni_v3_roundtrip",
  "chain": "base",
  "wallet": "0x...",
  "transactions": ["0x...", "0x...", "0x..."],
  "policy": "fifo",
  "expected": {
    "realized_pnl_usd": "412.88",
    "open_lots": [{ "asset": "WETH", "quantity": "0.5", "basis_usd": "1600.00" }],
    "gas_total_usd": "1.42",
    "refusals": []
  },
  "verified_against": "manual reconstruction + balanceOf at end block"
}
```

`verified_against` is mandatory. A PnL fixture whose expected value was produced by the engine under test proves nothing.

### 12.4 Property-based tests

The lot ledger is the right place for `proptest` (already a dev-dependency):

- Conservation: `Σ lot quantities == Σ net deltas` for any fact sequence
- Policy invariance: total realized+unrealized PnL over a fully closed position is identical under FIFO/LIFO/HIFO (only *timing* differs)
- Order sensitivity: shuffling facts within a block must not change end state; across blocks it must
- Idempotence: applying the same fact twice is rejected, not double-counted

### 12.5 The test that matters most

**Walk-forward backtest with a hard information barrier.** Split by time, never randomly. Train on `[T0, T1)`, evaluate on `[T1, T2)`, never let a feature version fitted on later data touch earlier evaluation. Report out-of-sample metrics only.

Random cross-validation on time-series financial data produces beautiful, entirely fictitious results. This is the single most common way a research platform convinces its owner to deploy capital on noise.

---

## 13. Development phases

### Phase 0 — Foundation *(2–3 weeks)*
Make the engine trustworthy on the target chain.
- R1 phantom deps · R2a chain-1 hardcodes · R2b Base registry · R2c Base/Uniswap fixtures
- **Exit:** ≥ 30 green Base fixtures; Uniswap V2/V3/V4 on Base classify correctly; ETH/WETH equivalence verified on 8453

*Nothing else starts until this is done. Every downstream number inherits these errors.*

### Phase 1 — The contract *(3–4 weeks)*
- R3 `TxFact` · R4 compute/render split · R5 crate split (primitives, registry, provider, engine)
- Escalation ladder (§8.2) + persistent trace cache
- **Exit:** `paralens-engine` links no IO crate; `TxFact` is versioned and stored as Parquet; Tier-0 classification works for Base swaps with zero trace calls

### Phase 2 — Facts at scale *(4–6 weeks)*
- Backfill Base fact history; forward launch collection (survivorship-safe from day one)
- `ti-marketstate` via event-sourced pool state; `ti-position` lot ledger + reconciliation
- **Exit:** full Base fact history queryable; PnL reconciles to on-chain balances within tolerance zero for spot assets on a 100-wallet sample

### Phase 3 — Research capability *(6–8 weeks)*
- `ti-features` with `AsOf` + leak suite; `ti-labels` with forward returns and rug detection
- `ti-research`: hypothesis harness, walk-forward backtester
- **Exit:** can state and statistically test *"does funding diversity predict sustained growth?"* end-to-end, with leak tests green

### Phase 4 — Decisions *(6–8 weeks)*
- `ti-strategy`, `ti-decision`, `ti-portfolio`, `ti-replay`
- Calibration tracking; paper trading
- **Exit:** the §7.2 `Decision` object emitted live; ≥ 3 months paper trading with calibration reported

### Phase 5 — Evaluation *(ongoing, no fixed end)*
- Learning loop; live/paper divergence analysis
- **Gate to capital:** the vision doc's own criterion — *demonstrate through historical replay and forward paper trading that at least one behavior-based strategy produces positive expected returns after realistic costs.* Realistic costs on Base means gas + slippage at real position size + MEV/sandwich losses + failed-tx cost. Most naive backtested edges do not survive that subtraction.

**Total to paper trading: ~6 months** — consistent with the vision document's stated horizon, with Phase 0+1 (foundation + contract) deliberately front-loaded at ~40% of the budget.

---

## 14. Risks, trade-offs, recommendations

### 14.1 Top risks

| # | Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| **1** | **Look-ahead bias invalidates all research** | High | Fatal | `AsOf<T>` (§10.4) + leak suite in CI + walk-forward only |
| **2** | **Survivorship bias in the launch database** | High | Fatal | Forward collection from `PoolCreated` events only. Never seed from a "top tokens" list |
| **3** | **Base classification is wrong and nobody notices** | **Already true** | Fatal | Phase 0. The chain-1 hardcode in L3 and 6-entry Base registry are live defects on the critical path |
| **4** | Silent PnL drift | Medium | High | Balance reconciliation (§9.4) with zero tolerance |
| **5** | Feature/label leakage through market state | Medium | High | Market state is a fold with a block bound; labels quarantined in `ti-labels` |
| **6** | Overfitting to 2024–26 Base regime | High | High | Walk-forward, regime tagging, out-of-sample gate, honest sample-size floors |
| **7** | Architecture astronautics — 21 crates, no edge | Medium | High | Phased introduction; every crate must earn two split criteria; Phase 0/1 create only four |
| **8** | RPC cost overrun during backfill | Medium | Medium | Escalation ladder + permanent artifact cache before backfill starts (Phase 1 precedes Phase 2 deliberately) |
| **9** | Solo-developer bus factor | High | Medium | Architecture-as-documentation; typed contracts; the corpus as executable spec |
| **10** | Edge exists but is uncapturable (MEV/slippage eats it) | Medium | High | Model execution cost from day one; paper-trade at realistic size, not $100 |

Risk 3 deserves the emphasis it gets. It is not a forecast — I verified it in the source. `lanes_equivalent` compares against `asset_lane_id(1, …)`, so on chain 8453 the ETH/WETH equivalence branch is dead code, and the registry has 6 Base entries against 111 mainnet ones. Any research dataset built before Phase 0 lands is built on a classifier that is partly blind on the target chain.

### 14.2 Trade-offs taken

| Decision | Chosen | Rejected | Why |
|---|---|---|---|
| Engine ↔ TIE coupling | Immutable fact contract | Direct function calls | Enables replay, caching, independent evolution, and a team boundary later. Costs one serialization hop |
| PnL input | Net inventory deltas | Swap-leg parsing | Correct under bundling/routing/partial fills — the cases that matter. ParaLens already produces deltas |
| Unpriced assets | Typed refusal | Zero or best-guess | A wrong number propagates silently into position sizing; a refusal stops at the boundary |
| Trace fetching | Escalation ladder | Always-trace | >95% RPC reduction; invariant checks make the cheap path safe |
| Crate granularity | Many small, phased | One large | Compile times, testability, and future ownership — but only introduced when both sides exist |
| Storage | Parquet + object store | Postgres for everything | Analytical scan patterns at millions of rows; Postgres keeps indexes/hot state |
| Chain scope | Base only, deeply | Multi-chain early | Correctness over coverage, per the brief. Multi-chain is a registry problem once R2a removes chain hardcodes |
| Accounting policy | Pluggable, FIFO default | FIFO hardcoded | Research must hold policy constant while varying strategy |

### 14.3 Recommendations

**Do first**
1. **Phase 0 in full, before any TIE work.** Every downstream artifact inherits classifier errors, and re-deriving a year of facts is expensive even with perfect caching.
2. **Start survivorship-safe launch collection immediately** — even before the feature pipeline exists. It is a `PoolCreated` log subscription writing to Parquet. Data not collected today is *unrecoverable*: dead tokens disappear from every API. This is the only task where a day's delay is permanent loss.
3. **Ship `TxFact` before writing a single feature.** Features written against `WalletClassifyRowV4` will all need rewriting.

**Do not do**
1. **Do not build modules 10–18 of the vision document yet.** Pattern discovery, prediction models, position management, and exit intelligence are downstream of an edge that has not been demonstrated. Build 1–9, prove signal, then continue.
2. **Do not chase 500–1000 features.** Start with 30–50 that encode real hypotheses. Feature count without out-of-sample validation is overfitting with extra steps.
3. **Do not add a second chain before Base is fully correct.** The brief says correctness over coverage; the codebase currently demonstrates why.
4. **Do not connect live capital before the calibration curve is honest.** If 89%-confidence decisions do not resolve favorably ~89% of the time, the confidence number is decoration and any Kelly-style sizing built on it is unsound.

**Preserve**
1. **"The corpus only grows."** Extend it to PnL, leaks, and reconciliation.
2. **The refusal model.** `EconomicRefusal`, `PriceFailure`, `DiscoveryTruth` — a system that says *"I cannot know this"* is worth far more than one that guesses. This instinct is the codebase's strongest asset and should propagate into the ledger, the feature store, and the decision object.
3. **L0 as the sole RPC seam.** It is what makes the offline corpus possible, and it is exactly what makes the escalation ladder implementable.

---

## Appendix A — Verified findings index

| Claim | Location |
|---|---|
| Registry: 111 mainnet vs 6 Base entries | `crates/core/src/registry/ethereum_v1.yaml` |
| `lanes_equivalent` hardcodes chain 1 | `crates/core/src/l3_structure/primitives.rs:26-27` |
| `CANONICAL_WETH_MAINNET` used chain-agnostically | `analysis.rs:142`, `reconstruction/movements/v4.rs:26` |
| 13 corpus fixtures (10 lending, 1 swap, 1 Base) | `crates/core/tests/corpus/` |
| `WalletClassifyRowV4`: 94 fields, 77 `String` | `crates/wallet/src/presentation/intel_row.rs:36` |
| Compute + render fused | `crates/wallet/src/presentation/report/wallet_intel.rs` (1,944 lines) |
| Phantom deps in core | `crates/core/Cargo.toml` vs grep over `crates/core/src/` |
| No cost-basis engine | grep `fifo|cost_basis|unrealized` → refusals only |
| In-memory-only trace cache | `crates/core/src/reconstruction/cache/memory.rs` (92 lines) |
| 12 `eth_call` sites in pricing | `crates/core/src/economic_valuation.rs` |
| `ChainProvider` is a 4-method seam | `crates/core/src/reconstruction/ingestion/mod.rs:100` |
| Snapshot injection already exists | `AnalyzeOptions::price_snapshot`, `analysis.rs` |
| Invariant checks exist as warnings | `debug_assert_invariants`, `analysis.rs` |
| Workspace builds clean, 0 warnings | `cargo build --workspace` |
