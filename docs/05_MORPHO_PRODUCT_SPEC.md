# 05 — Morpho Protocol Intelligence: The Sellable Product

> The definitive product + architecture spec. This supersedes the framing in
> [`03_PROTOCOL_INTELLIGENCE_MORPHO.md`](03_PROTOCOL_INTELLIGENCE_MORPHO.md)
> (which stays as the engine/registry reference). This document answers one
> question with proof: **what do we build so the Morpho team asks to pay us —
> and why can no one else ship it?**

---

## 0. The one sentence

**ParaLens turns every transaction touching Morpho into market-attributed,
user-classified, reconciliation-verified intelligence — the trace-level "who did
what, in which market, and is it dangerous" that Morpho's own subgraph, Dune, and
DefiLlama structurally cannot produce.**

Everyone can count TVL. Nobody else reconstructs *intent + actor + market + risk*
from the execution trace and proves the numbers against chain state. That gap is
the product.

---

## 1. Why this wins (the thesis)

### 1.1 The market's blind spot

Morpho Blue is a **single singleton contract** (`0xBBBB…EEFFCb`). Every market
lives *inside* it, keyed by an opaque `bytes32` marketId (indexed `topic1` on
every event). MetaMorpho vaults (ERC-4626) sit on top, run by curators
(Gauntlet, Steakhouse, Re7…) who route depositor capital across Blue markets.

This architecture creates a **structural intelligence gap**:

| Tool | What it sees | What it misses |
|------|--------------|----------------|
| Morpho subgraph / API | End-state balances, per-market totals | *Behavior*: who is a liquidator vs a whale vs a bot; multi-leg intent; cross-protocol context |
| Dune | Whatever an analyst hand-decodes | Trace-level attribution; batched/embedded actions; verified PnL; automation across queries |
| DefiLlama | TVL, aggregate flows | Everything actor-level |
| Chainalysis/Nansen | Wallet labels, generic flows | Protocol-native semantics (market health, curator rotation, liquidation forensics) |

Nobody sells **"which wallet is quietly exiting the wstETH/USDC market before the
others, and is that the same cohort that front-ran the last depeg."** That
sentence is only answerable from classified traces + user history + market
resolution — exactly the three things ParaLens produces.

### 1.2 Why *we* can build it and others can't (cheaply)

The hard part is already done. Our engine (`crates/core`, L0→L6) already:

- Reconstructs every tx from its trace (the only RPC seam is L0).
- Classifies intent (`LendingDeposit`, `LendingWithdraw`, `Borrow`, `Repay`,
  `Liquidation` — see [`intent.rs`](../crates/core/src/l5_composition/intent.rs)).
- Decodes all 7 Morpho Blue events + 8 selectors, with `onBehalf` / `receiver` /
  `caller` / `borrower` / `liquidator` and the `marketId` topic already parsed
  into `Evidence.logs`
  ([`ethereum_v1.yaml`](../crates/core/src/registry/ethereum_v1.yaml) L1175–1273).
- Verifies computed balances against chain state (`reconcile` bin,
  `crates/wallet/src/reconciliation`).

The registry even supports `topic1` extraction as a first-class field
(`FieldLocation::Topic(1)`), so **marketId is a surfacing task, not a research
task.** The moat is the engine; the product is the aggregation + delivery on top.

### 1.3 Why now

Morpho is the fastest-growing lending primitive, permissionless market creation
means **market sprawl** (thousands of markets, opaque ids), and the curator model
concentrates depositor risk in a few hands. The protocol's own team is
drowning in "is this normal?" questions with no actor-level lens. The pain is
acute and growing — the definition of a wedge.

---

## 2. Who pays, and for what (buyer map)

We are not selling "a dashboard." We are selling **answers to three teams'
recurring nightmares.**

### Buyer A — Risk / Protocol Ops (fastest close, lands first)
> "A market is bleeding supply. Utilization spiked. Is it one whale or a
> coordinated exit? Is it *before* oracle stress? Are liquidations clearing or
> failing?"

**They pay for:** market-level flow + withdrawal-concentration + liquidation
health + deviation alerts. This is the wedge.

### Buyer B — Curators / MetaMorpho partners (highest ACV)
> "Is smart money entering or fleeing *my* vault? Is another curator rotating
> into a thin-liquidity market I'm exposed to? Are my allocators behaving?"

**They pay for:** per-vault depositor cohorts, allocator behavior, cross-market
rotation, competitor vault comparison. Each curator is a separate paying account.

### Buyer C — Growth / BD (steady, lower urgency)
> "Which integrators/frontends drive net-new borrowers, not just volume?"

**They pay for:** integrator attribution + new-vs-returning user cohorts.
(Weaker wedge — Morpho can approximate this internally. Bundle, don't lead.)

### Buyer D — Morpho DAO / token holders (credibility + reach)
> "Give the community a trustworthy, non-marketing view of protocol health."

**They pay for (grant/retainer):** a public, reconciliation-verified health
brief. Low ACV, high distribution and logo value.

**Sales order:** A → B → (C bundled) → D as reference.

---

## 3. The wedge (lead with this, cut the rest)

> **"Withdrawal-concentration, liquidation forensics, and whale-exit detection —
> per Morpho market — with numbers you can verify against chain state."**

Usage/intent mix is commoditized (they have it). Our differentiation is
**behavior + risk + market attribution + verifiability.** Every product surface
below is scored on the one test that matters:

> **Can Morpho get this from their subgraph/Dune today? If yes, it's table
> stakes — demote it. If no, it's the wedge — lead with it.**

---

## 4. Product surfaces (the features)

Six surfaces. Each: the buyer's question → the data behind it → why it's unique →
what the output looks like. Surfaces marked **★ WEDGE** are the reasons-to-pay;
the rest are supporting context.

### 4.1 ★ Market Intelligence (`marketId`-resolved)

**Question (Risk/Ops):** "Which of my markets are growing, cooling, or being
abandoned — and by whom?"

**Data:** every Blue event's `topic1` = marketId, joined to
`(loanToken, collateralToken, LLTV, oracle, IRM)` from `CreateMarket`. Per market
per day: supply / withdraw / borrow / repay / collateral in-out / liquidations,
unique users, net flow, and the **top movers**.

**Why unique:** the subgraph gives you market *totals*; we give you market
*behavior* — the specific wallets, whether a withdraw is part of a batch or a
naked exit, and whether the mover is a liquidator/whale/bot. And we resolve the
opaque id to human `wstETH/USDC · 86% LLTV`.

**Output (excerpt):**
```
MARKET  wstETH / USDC · 86% LLTV · AdaptiveCurveIRM
  7d:  supply +$4.2M   withdraw −$11.8M   borrow +$0.9M   net −$6.7M  ▼ COOLING
  users: 38 (▼ from 61)   liquidations: 2 (both cleared)
  top exit: 0xb4fb…59c1  −$8.0M in 10 txs (see User profile)
  FLAG: 71% of withdrawals came from 3 wallets — concentrated exit
```

### 4.2 ★ Whale-Exit & Concentration Radar

**Question (Risk/Ops):** "Who can move this market, and are they moving?"

**Data:** per-market and protocol-wide concentration (top-1/5/10/25 share of
supply and of withdraw flow), plus **withdrawal velocity vs a rolling baseline**.

**Why unique:** the sample already shows *top 10 wallets = 72% of net flow, one =
27%*. Turned into a per-market, baseline-relative signal — "top-3 withdraw
velocity is 3× the 30-day norm in this market" — it becomes an early-warning
system no aggregate tool provides.

**Output:** ranked exposure ledger + a per-market "exit pressure" score with the
wallets named and linked to their profiles.

### 4.3 ★ Liquidation Forensics

**Question (Risk/Ops + Curators):** "Are liquidations healthy? Who runs my
liquidations? Are attempts failing?"

**Data:** `Liquidate` events (liquidator = indexed `caller`, borrower = indexed
`onBehalf`), seized/repaid amounts, and — critically — **liquidations embedded
inside Batch txs** and **reverted liquidation attempts**.

**Why unique + why the current dashboard is wrong:** our own sample has **~23
liquidation-motif txs**, but the v0 dashboard shows "Liquidation 0%" because it
counted top-level `category`, not the `Liquidate` motif inside batches. Event
indexers make the same mistake. We catch batch-embedded and failed liquidations —
that is genuinely hard to get elsewhere.

**Output:** liquidator leaderboard (count, markets, $ seized, success/revert
rate), per-market liquidation timeline, and "failed liquidation cluster" alerts
(a live risk signal — collateral not clearing).

### 4.4 ★ Smart-Money & User Enrichment

**Question (Curators + Risk):** "Who are my most important users — really — and
what are they?"

**Data:** auto-select the top N signers from the protocol feed, run the full
wallet layer on each (`build_wallet_intel` archetypes + FIFO PnL with sellability
haircut + `reconcile`), and attach an enriched profile. Classify each into a
**protocol-native cohort**: `whale_supplier`, `serial_borrower`,
`liquidator_bot`, `curator_allocator`, `batch_integrator`, `one_shot`,
`revert_prone`.

**Why unique + why v0 is wrong:** v0's "smart money" is just wallets ranked by
`net_usd`, every `realized_pnl_usd` is `null`, and every tag is `"lending"`.
That's "big movers," not intelligence. Real enrichment (archetype + verified PnL +
reconcile status) is the thing Dune/Nansen don't do at protocol grain.

**Output (per top wallet):**
```
0xe7cd…d4b5   LIQUIDATOR BOT (conf 0.86 · reconciled ✓ drift $0)
  8 liquidations across 3 markets · $1.2M seized · 0 reverts
  cadence: 1 tx/block · funds from 0x… (relayer) · active 41 days
```

### 4.5 Usage & Flow (supporting context — demote, don't lead)

Intent mix, daily throughput, token flows. **Table stakes** — Morpho has this.
Keep it as the "context" tab, framed as "and here's the baseline you already
know," so the wedge tabs pop against it. Never the headline.

### 4.6 MetaMorpho / Curator Intelligence (the enterprise expansion)

**Question (Curators):** "Is capital entering or fleeing my vault, who are my
depositors, and how are my allocators rotating across Blue markets?"

**Data:** seed top vaults + `MetaMorphoV1_1Factory` (`0x1897…5c24`) in the
registry; ERC-4626 `deposit`/`withdraw` → share mint/burn resolved to underlying
via `convertToAssets` (`Erc4626Share` relation); allocator txs = the vault's
reallocations across Blue markets.

**Why unique:** *most depositor value and risk asymmetry lives at the vault
layer*, and it's invisible in TVL. "Gauntlet USDC Core rotated 12% into a
thin-liquidity market this week" is a sentence a competing curator or the risk
team would pay a lot for.

**Output:** per-vault depositor cohort + flow, allocator rotation map, and a
curator comparison board.

### 4.7 Deviation & Alerting (the subscription)

**Question (all):** "Tell me when something breaks the pattern — before I read
about it."

**Data:** rolling per-market / per-vault / per-cohort baselines; alert on
z-score breaks (withdrawal velocity, concentration jump, liquidation failure
cluster, new-whale entry, curator rotation).

**Why unique:** this is only possible *because* every prior surface is
actor-and-market-attributed. It converts a one-off report into **recurring
revenue** (weekly brief + real-time webhook).

---

## 5. Technical architecture

### 5.1 The corrected pipeline (this is the core fix)

**v0 was architecturally wrong:** it ran `fetch_wallet` *on the Morpho contract
address as if it were a wallet*, producing the archetype misfire ("Retail trader
45%"), a meaningless $10M FIFO PnL, and one merged stream over 247 users.

**Correct protocol pipeline:**

```
                    registry (ethereum_v1.yaml)
                          │  contracts_by_protocol("morpho_blue")  ← exists
                          ▼
        ProtocolDefinition { morpho_blue + MetaMorpho vaults }     ← from_registry exists
                          │  contract set
                          ▼
   protocol_activity_query(contracts, from..to)                   ← BUILD (HyperSync and_to + LogFilter)
                          │  every tx touching the set
                          ▼
   analyze_transaction() per tx  ──►  TransactionAnalysis          ← engine, reused verbatim
                          │
        ┌─────────────────┼───────────────────────────────┐
        ▼                 ▼                                ▼
  group by marketId   group by signer                 detect risk
  group by vault      → cohort classify                → concentration
  group by day        → top-N deep enrich              → liq forensics
        │              (wallet layer + reconcile)       → deviation vs baseline
        └─────────────────┴───────────────────────────────┘
                          ▼
        ProtocolIntelReport  (rich schema §6)
                          ▼
   dashboard  +  JSON/REST API  +  weekly brief  +  webhook alerts
```

**The gate that must ship first:** protocol-scoped runs must **never** invoke the
wallet-archetype model on the protocol contract. Archetypes are for the *enriched
top-N user wallets* only (§4.4), never the aggregate.

### 5.2 What already exists (do not rebuild)

Precise, verified against the tree:

| Capability | Where | Status |
|-----------|-------|--------|
| Trace → intent/motif/actor/economics | `crates/core` L0–L6 | ✅ done |
| Morpho events (7) + selectors (8), marketId=`topic1` decoded | `ethereum_v1.yaml` L1175–1273 | ✅ done |
| `topic1` extractable as a registry field | `FieldLocation::Topic(1)`, `registry/types.rs` | ✅ done |
| Lending intents | `intent.rs` (`LendingDeposit`…`Liquidation`) | ✅ done |
| `ProtocolDefinition::from_registry` + `contracts_by_protocol(chain,proto)` | `crates/protocol/src/definition.rs`, `registry/resolver.rs:194` | ✅ done |
| Usage rollup (intents/daily/tokens) | `crates/protocol/src/usage.rs` | ✅ done (v0) |
| Smart-money by net_usd | `crates/protocol/src/smart_money.rs` | ⚠️ shallow (see §4.4) |
| CSV feed loader | `crates/protocol/src/activity.rs` | ✅ done |
| Balance reconciliation | `crates/wallet/src/reconciliation`, `reconcile` bin | ✅ done |
| Wallet archetypes + FIFO PnL + haircut | `crates/wallet` | ✅ done |

**Insight:** ~70% of the "missing" data is already inside `Evidence`/the registry
and just isn't projected out. This spec is mostly *surfacing + aggregation*.

### 5.3 What to build, by layer

Dependencies still point down: `protocol → wallet → core`.

#### Core (`crates/core`) — surface what the engine already computes
- **C1 — Morpho action + marketId on the report.** Add event-field extraction so
  each Morpho log yields `{ market_id: B256, action: Supply|Withdraw|Borrow|Repay|
  SupplyCollateral|WithdrawCollateral|Liquidate, on_behalf, receiver, caller }`.
  Topic1 extraction already exists; add a typed projection
  (`MorphoActionRef`) onto `TransactionAnalysis` and new CSV columns
  (`morpho_market_id`, `morpho_action`, `morpho_on_behalf`, `morpho_counterparty`).
  *Cheap — data is in `Evidence.logs`.*
- **C2 — Batch leg decomposition.** Expose the already-detected sub-motifs of a
  Batch tx as `batch_legs: [{ intent, market_id, token, usd }]` (fixes the
  "liquidation hidden in batch" bug at the source).
- **C3 — marketId → MarketParams index.** Ingest `CreateMarket` events (and/or an
  on-chain `idToMarketParams` read, cached) into a
  `market_registry: HashMap<B256, MarketParams>`; add label resolution
  (`wstETH/USDC · 86%`). Ships as a registry-adjacent cache, offline-testable.
- **C4 — MetaMorpho registry seed.** Top vaults as
  `ContractEntry{protocol:"metamorpho", role:Vault}`, the factory as
  `FactoryEntry`, and `Erc4626Share` `AssetRelation`s for share→underlying.
  (Enables §4.6; also unblocks correct pricing/reconcile of vault shares.)
- **Corpus (THE RULE):** mint fixtures — Morpho supply, borrow, **liquidate
  (standalone)**, **liquidate-inside-batch**, and a MetaMorpho vault deposit —
  under `crates/core/tests/corpus/lending/morpho_*`. Green before shipping.

#### Wallet (`crates/wallet`) — turn "big movers" into "smart money"
- **W1 — Protocol-user cohort classifier.** Given one signer's protocol-scoped
  txs, emit a cohort (`whale_supplier` / `serial_borrower` / `liquidator_bot` /
  `curator_allocator` / `batch_integrator` / `one_shot` / `revert_prone`) with
  evidence. This is a *protocol-native* classifier, distinct from the generic
  wallet archetype.
- **W2 — Enriched top-N profile.** For the top N signers: run `build_wallet_intel`
  + FIFO/haircut PnL + `reconcile`, and package
  `EnrichedUser { cohort, archetype, realized_pnl_usd, reconcile_status, ... }`.
  Fixes the `realized_pnl_usd: null` / `tags:["lending"]` emptiness.

#### Protocol (`crates/protocol`) — the actual product object
- **P1 — `protocol_activity_query`** (HyperSync `and_to` + `LogFilter` over the
  contract set) so we fetch *protocol* activity directly, not via `fetch_wallet`.
- **P2 — Market rollups** keyed by `market_id` (§4.1) + concentration/velocity
  (§4.2) + liquidation forensics (§4.3) using C1/C2.
- **P3 — Enriched leaderboard** wiring W1/W2 into `smart_money` (replacing the
  net_usd-only ranking; rank by sellable PnL + cohort, never fabricate).
- **P4 — MetaMorpho rollups** (§4.6) once C4 lands.
- **P5 — Baselines + deviation** (§4.7): persist per-key rolling stats
  (Postgres tables already migrated) and emit `deviations: [...]`.

#### Apps (`apps/*`)
- **A1 — `morpho` bin**: add `--markets`, `--enrich-top N`, `--baseline <dir>`;
  emit the rich `protocol_intel.json`.
- **A2 — Server endpoints**: `GET /protocol/morpho/markets`,
  `/users`, `/liquidations`, `/risk`, `/vaults`; `POST /alerts` (webhook reg).
- **A3 — Dashboard**: rebuild on the six wedge surfaces (§4), drop the archetype
  misfire, demote Usage.

### 5.4 marketId extraction — worked detail (proof it's cheap)

Every Morpho event already lands in `Evidence.logs` as an `AttributedLog` with
`topics: Vec<B256>` and a resolved registry `EventEntry`. For any Morpho event,
`topics[1]` **is** the marketId. C1 is:

1. In the report projection, for each log whose `topic0` matches a `morpho_blue`
   event, read `topics[1]` → `market_id`, `topics[2]/[3]` → the indexed
   address fields per the event's schema (already annotated in the YAML).
2. Emit `MorphoActionRef` list on `TransactionAnalysis`; flatten into CSV.
3. Aggregation groups by `market_id`.

No new RPC, no new trace parsing. This is why the market view is weeks, not
months.

---

## 6. Data model — `ProtocolIntelReport` v2

The delivered artifact. Backward-compatible superset of today's
`protocol_intel.json`.

```jsonc
{
  "protocol": { "id": "morpho_blue", "name": "Morpho Blue", "chain_id": 1,
                "contract_count": 1, "vault_count": 12 },
  "window": { "from_block": …, "to_block": …, "from_date": "…", "to_date": "…",
              "tx_count": 1000, "baseline_days": 30 },

  "markets": [
    { "market_id": "0x…", "loan": "USDC", "collateral": "wstETH",
      "lltv": 0.86, "oracle": "0x…", "irm": "AdaptiveCurve", "label_confidence": "resolved",
      "supply_usd": …, "withdraw_usd": …, "borrow_usd": …, "repay_usd": …,
      "collateral_in_usd": …, "collateral_out_usd": …, "net_flow_usd": …,
      "unique_users": 38, "unique_users_delta": -23,
      "liquidations": { "count": 2, "seized_usd": …, "failed": 0 },
      "concentration": { "top1_withdraw_pct": 71, "top3_withdraw_pct": 92 },
      "trend": "cooling", "top_movers": ["0xb4fb…59c1", …] }
  ],

  "vaults": [   /* §4.6, when MetaMorpho seeded */
    { "vault": "0x…", "name": "Gauntlet USDC Core", "curator": "Gauntlet",
      "loan": "USDC", "deposits_usd": …, "withdraws_usd": …, "net_flow_usd": …,
      "depositor_cohorts": { "whale": 4, "retail": 120 },
      "allocations_changed": [ { "market_id": "0x…", "delta_usd": … } ] }
  ],

  "liquidations": {
    "total": 23, "seized_usd": …, "failed": 2,
    "by_liquidator": [ { "wallet": "0xe7cd…d4b5", "count": 8, "seized_usd": …,
                         "markets": ["0x…"], "revert_rate": 0.0 } ],
    "by_market": [ … ], "timeline": [ … ] },

  "users": {
    "unique": 247,
    "cohorts": { "whale_supplier": 25, "serial_borrower": 12, "liquidator_bot": 6,
                 "curator_allocator": 3, "batch_integrator": 9, "one_shot": 126,
                 "revert_prone": 4 },
    "concentration": { "top1_pct": 27.3, "top10_pct": 72.2, "top25_pct": 91.1 },
    "top_wallets": [
      { "wallet": "0xb4fb…59c1", "cohort": "whale_supplier",
        "archetype": "Positional lender", "tx_count": 10,
        "realized_pnl_usd": 84210.55, "sellable_pnl_usd": 81900.10,
        "reconcile_status": "verified", "drift_usd": 0.0,
        "markets": ["0x…"], "top_intent": "LendingWithdraw",
        "first_block": …, "last_block": …, "notes": "…" }
    ] },

  "risk": {
    "withdrawal_velocity_z": 3.1, "revert_rate": 0.04,
    "reverts_by_wallet": [ … ], "flagged_actor_pct": 0.0,
    "exit_pressure_markets": [ { "market_id": "0x…", "score": 0.82 } ] },

  "integrators": [ { "label": "Morpho Bundler", "address": "0x…",
                     "tx_pct": 18, "volume_usd": …, "new_users": 12 } ],

  "usage": { /* today's rollup — kept, demoted to "context" */ },

  "deviations": [
    { "kind": "withdrawal_velocity", "market_id": "0x…", "z": 3.1,
      "message": "top-3 withdraw velocity 3.1σ above 30d baseline", "severity": "high" }
  ],

  "data_quality": {
    "priced_tx_pct": 81.6, "reconciled_wallets": 25, "reconcile_pass_pct": 96,
    "unresolved_markets": 2, "caveats": [ "…" ] }
}
```

Every dollar figure that is a wallet claim (top_wallets PnL) is
**reconciliation-tagged**; every aggregate carries `priced_tx_pct`. No number
ships without a provenance flag.

---

## 7. Correctness & trust (the moat competitors can't fake)

This is what makes a *risk* team sign, not just admire.

1. **Reconciliation-verified.** Top wallets' balances are replayed and checked
   against chain state (`reconcile`); each ships a `reconcile_status` +
   `drift_usd`. A risk buyer trusts a number that survives an on-chain check.
2. **Sellability haircut on PnL.** Rankings use phantom-free (sellable) PnL, never
   raw unrealized — the "$10M FIFO artifact" failure mode is designed out.
3. **Self-disclosed caveats.** The engine emits its own `data_quality.caveats`
   (unpriced %, unresolved markets, window bounds). Honesty is a *feature* for a
   risk audience and a differentiator vs marketing dashboards.
4. **The corpus only grows.** Every Morpho tx type we classify lands a permanent
   fixture; a later fix can never silently regress an earlier win. This is a
   credibility story ("we can't quietly break your numbers") you can *sell*.
5. **Deterministic + offline-testable.** L1–L6 are pure given L0, so results are
   reproducible and auditable — unlike a pile of Dune SQL.

---

## 8. Delivery surfaces

| Surface | What | Buyer | Cadence |
|---------|------|-------|---------|
| **Interactive dashboard** | Six wedge tabs (§4), single self-contained HTML on the shared design system (`tmp/_shared/paralens-dashboard`) | All | On-demand |
| **JSON / REST API** | `protocol_intel.json` v2 + per-surface endpoints | Curators, integrators (programmatic) | Live |
| **Weekly Morpho Risk Brief** | Auto-generated PDF/markdown: market trends, top movers, liquidation health, deviations | Risk/Ops, DAO | Weekly (**the subscription**) |
| **Real-time webhooks** | Deviation alerts (Slack/Discord/webhook): exit pressure, failed-liq cluster, new whale, curator rotation | Risk/Ops, Curators | Event-driven |

The dashboard sells the first call. The **brief + webhooks are the recurring
revenue** — a risk product proves itself the day something breaks, so the alert
is the product, not the chart.

---

## 9. Build roadmap (phased, always-green)

Each phase is independently demoable and ships a green `cargo test --workspace`.

| Phase | Ships | Unlocks | Est. |
|-------|-------|---------|------|
| **P0 — Correct the pipeline** | `protocol_activity_query` (P1); archetype gate; C1 marketId + C2 batch legs on CSV/report; corpus fixtures | Honest, market-attributed feed | 1–2 wk |
| **P1 — Market Intelligence (WEDGE)** | C3 marketId→params; P2 market rollups + concentration + **liquidation forensics**; dashboard rebuild | §4.1–4.3, the demo that sells | 2–3 wk |
| **P2 — User Intelligence** | W1 cohort classifier; W2 enriched top-N (+reconcile); P3 real smart-money | §4.4 — the "only ParaLens" surface | 2–3 wk |
| **P3 — Delivery** | Server endpoints (A2); weekly brief generator; webhook alerts (P5 baselines) | §7–8, recurring revenue | 2 wk |
| **P4 — MetaMorpho (EXPANSION)** | C4 vault seed + ERC-4626; P4 vault rollups + curator board | §4.6 — enterprise ACV | 3–4 wk |
| **P5 — Deviation product** | Full baseline store + alert tuning | §4.7 — the subscription moat | 2 wk |

**Run a 90-day fetch spanning a stress event** before the first serious pitch — a
calm 6.5-day slice cannot show the moment a risk product earns its fee.

---

## 10. Packaging & pricing

Sell **outcomes and cadence**, not seats.

| Tier | Who | Includes | Indicative |
|------|-----|----------|-----------|
| **Pulse** (self-serve) | Analysts, small curators | Dashboard + JSON, monthly refresh | low $/mo |
| **Risk** (core) | Morpho risk/ops, large curators | Live API + weekly brief + webhook alerts + reconciled top-users | mid four-figure $/mo per protocol scope |
| **Curator** | Each MetaMorpho curator | Vault-scoped intel + competitor board | per-curator seat |
| **Protocol partnership** | Morpho Labs / DAO | All surfaces + public health brief + custom signals + support | annual retainer / grant |

Land with **Risk** on Morpho core, expand to **Curator** accounts (each curator
is a new logo), anchor with a **DAO** retainer for credibility.

---

## 11. GTM & PMF validation (do this before over-building)

Validate willingness-to-pay with the wedge, not the whole platform.

**The five questions to ask Morpho (discovery, not pitch):**
1. "When a market's utilization spikes, what's your workflow — and what's
   missing?" → validates §4.1/4.2.
2. "Do curators ask you for user-level intelligence, or only vault TVL?" →
   validates §4.6.
3. "Would you pay for liquidation-bot identification + market attribution from
   traces?" → validates §4.3.
4. "Is integrator attribution a gap, or do you already have it?" → scores §4.5.
5. "When did you last miss a risk signal until it was too late?" → sizes the pain
   for §4.7.

**Signal → action:**
- #1 or #5 hot → build P1 (Market/Risk) first. *(default assumption)*
- #2 hot → pull P4 (MetaMorpho) forward.
- only #3 → you're selling to liquidator analytics, reposition.

**The pilot:** one market or one curator vault, 90-day window incl. a stress
event, weekly brief for 4 weeks, one "we'd have missed this" moment. Convert on
the alert that would have saved them.

---

## 12. Moat & risks

**Moat:**
- The **classification engine** (L0–L6 + registry + reconciliation) is years of
  work; the product is a thin, high-value cap on it. Competitors would have to
  rebuild the trace engine to match market+actor attribution.
- **Verifiability** (reconcile + haircut + corpus) is a trust story a risk buyer
  can't get from Dune SQL or a subgraph.
- **Protocol-native semantics** compound: each modeled protocol reuses the whole
  stack; Morpho excellence is the template.

**Risks & mitigations:**
- *Morpho builds it internally.* → We're trace-native + cross-protocol + verified;
  their subgraph is state-native. Partner (DAO retainer) rather than compete.
- *marketId label gaps.* → Resolve via `CreateMarket`/on-chain read with
  `label_confidence`; never show a raw id without a badge.
- *Thin sample.* → 90-day, stress-spanning windows are mandatory pre-pitch.
- *Curator data sensitivity.* → Vault intel is scoped per paying curator; public
  brief is aggregate-only.

---

## 13. Definition of done (for "sellable")

1. Pipeline is protocol-scoped and correct (no archetype-on-contract misfire).
2. Every Morpho tx resolves to a **market**; liquidations (incl. batch-embedded &
   failed) are caught.
3. Top users are **enriched + reconciled** (cohort, verified PnL), not net_usd
   rows.
4. A **weekly brief + webhook alert** exist and fired at least one real signal on
   a stress-window backtest.
5. The dashboard leads with the **wedge** (market/risk/liquidation/users), demotes
   usage, and states its caveats.
6. `cargo test --workspace` green, corpus includes the new Morpho fixtures.

When those six hold, the pitch is about **price, not proof** — and the six
surfaces answer questions Morpho literally cannot ask their own tools today.
```
