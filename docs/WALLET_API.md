# ParaLens Wallet Engine — Architecture & Feature Specification

> **⚠ Status (2026-07): partially superseded.** The wallet layer is an analytics
> aggregation over the transaction engine, not a parallel L7–L10 engine. Position
> accounting, portfolio FIFO PnL, sellability haircuts, reconciliation, and
> Postgres persistence described below were **removed**; see
> [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md). The shipped wallet
> output is the `fetch_wallet --report` bundle (CSV + intel JSON + brief +
> analytics HTML + episodes + AI prompt).

**Status:** Planning document

**Audience:** Engineering, product, analyst stakeholders

**Premise:** Transaction engine (L0–L6) is production-grade. Wallet intelligence today lives in `fetch_wallet` + presentation (`wallet_intel.rs`) — useful prototypes, not a durable engine.

---

## 1. Executive Summary

ParaLens today answers: **"What happened in this transaction?"**

The wallet engine must answer:

| Question | Who pays for it |

|----------|-----------------|

| What kind of actor is this wallet? | Compliance, MEV desks, funds |

| What strategy does it run across txs? | Bot operators, researchers |

| Who does it interact with? | Investigators, chain analytics |

| What is its PnL and capital efficiency? | Traders, allocators |

| Are there similar wallets / same operator? | Security, alpha hunters |

| What changed since last week? | Monitoring, alerts |

**Core thesis:** Wallet endpoints are the product. Transaction analysis is the atomic unit; wallet composition is where intelligence compounds.

```mermaid

flowchart TB

    subgraph ingest [Ingestion]

        HS[HyperSync wallet index]

        RPC[Trace RPC / prestate]

        DS[(Object store: L0 artifacts)]

    end

    subgraph tx_engine [Transaction Engine L0-L6]

        AT[analyze_transaction]

        TXR[TxReport / ClassifyRow]

    end

    subgraph wallet_engine [Wallet Engine L7-L9 - TO BUILD]

        REPLAY[Chronological replay]

        PAT[Pattern detector]

        ARCH[Archetype classifier]

        PNL[Position accounting]

        GRAPH[Counterparty graph]

    end

    subgraph store [Storage]

        PG[(PostgreSQL)]

        CH[(ClickHouse)]

        RD[(Redis)]

    end

    subgraph api [API Layer]

        WAPI[Wallet endpoints]

        TXAPI[POST /analyze - exists]

    end

    HS --> AT

    RPC --> AT

    AT --> DS

    AT --> TXR

    TXR --> REPLAY

    REPLAY --> PAT

    REPLAY --> PNL

    PAT --> ARCH

    PAT --> GRAPH

    ARCH --> PG

    TXR --> CH

    GRAPH --> PG

    PG --> WAPI

    CH --> WAPI

    RD --> WAPI

    TXAPI --> AT

```

---

## 2. Current State (What You Already Have)

### Transaction engine — mature

```

analyze_transaction(provider, tx_hash) → TransactionAnalysis

```

Layers L0–L6, corpus-tested, `POST /analyze` live on Railway (stateless, no cache).

### Wallet prototype — CLI-only, presentation-heavy

| Component | Location | Role today |

|-----------|----------|------------|

| Wallet index fetch | `fetch_wallet.rs` + HyperSync | Pull tx list for address |

| L0 cache | `.paralens_data/` | File-based RPC/HyperSync cache |

| Row projection | `WalletClassifyRowV4` | Flatten `TransactionAnalysis` per tx |

| Cross-tx aggregation | `wallet_intel.rs` | KPIs, episodes, archetype scoring |

| Multi-tx PnL | `position_accounting/` | FIFO replay (partially wired) |

| Report bundle | `write_report()` | CSV, HTML, JSON, brief, AI prompt |

| Product vision | `docs/v4/wallet_archtypes_report.md` | Modular dossier concept |

### Critical gap

`wallet_intel.rs` is **presentation logic**, not an engine layer:

- No `WalletAnalysis` type analogous to `TransactionAnalysis`

- No wallet corpus / invariants (violates THE RULE at wallet scope)

- Archetype scoring is heuristic rules in report code, not a versioned classifier

- Episodes are proximity-based (≤12 blocks), not causally linked

- No incremental sync — full re-classify on every run

- No API — wallet value is locked in `tmp/` artifacts

---

## 3. Extended Layer Model

Extend the engine map without polluting L0–L6 purity:

| Layer | Module (proposed) | Input | Output |

|-------|-------------------|-------|--------|

| **L7 Replay** | `src/l7_replay/` | Ordered `TransactionAnalysis[]` | `WalletTimeline`, checkpoints |

| **L8 Patterns** | `src/l8_patterns/` | Timeline + rows | `PatternMatch[]`, `Episode[]`, `Sequence[]` |

| **L9 Wallet Meaning** | `src/l9_wallet/` | Patterns + aggregates | `WalletKind`, `WalletProfile`, confidence + evidence |

| **L10 Wallet Economics** | wraps `position_accounting` | Replay records | `WalletPnL`, exposure, capital efficiency |

| **Presentation** | `presentation/wallet_report/` | `WalletAnalysis` | JSON/HTML/dossier modules |

**Entry point:**

```rust

analyze_wallet(provider, address, WalletAnalyzeOptions) -> WalletAnalysis

```

`WalletAnalysis` should contain:

- `profile: WalletProfile` — archetype, tags, KPIs, observation window

- `timeline: WalletTimeline` — ordered tx summaries with block continuity

- `patterns: Vec<PatternMatch>` — detected behavioral patterns

- `episodes: Vec<Episode>` — multi-step strategy clusters

- `economics: WalletEconomics` — realized/unrealized PnL, gas efficiency

- `graph: CounterpartyGraph` — top counterparties, protocol affinity

- `hypotheses: Vec<ArchetypeHypothesis>` — scored with evidence/contradiction

- `data_quality: DataQuality` — coverage, unpriced %, classification gaps

- `engine_version: u32` — for corpus pinning

L0–L6 remain pure. L7+ consumes their outputs only.

---

## 4. Database Architecture

### Recommendation: Hybrid OLTP + OLAP

Do **not** put everything in one database. Wallet analytics has three distinct access patterns:

| Pattern | Example query | Best store |

|---------|---------------|------------|

| **Point lookup** | "Profile for 0xbdb3…" | PostgreSQL + Redis cache |

| **Scan + aggregate** | "All MEV searchers with >80% AggregatedSwap in last 30d" | ClickHouse |

| **Graph traversal** | "Wallets that share signers with this address" | PostgreSQL (adjacency) |

| **Blob storage** | Raw trace, full `TransactionAnalysis` | S3/R2 (or local `.paralens_data` in dev) |

### Primary: PostgreSQL 16+

**System of record** for wallet entities, job state, API-facing data, and relational joins.

Core tables:

```sql

-- Wallet entity

wallets (

  chain_id, address, primary_kind, confidence,

  tags[], first_seen_block, last_seen_block,

  tx_count_classified, engine_version,

  profile_json, -- materialized WalletProfile

  feature_vector, -- for similarity search (pgvector optional)

  updated_at

)

-- Classified transaction facts (hot set, last N per wallet)

wallet_transactions (

  chain_id, wallet_address, tx_hash, block_number, block_timestamp,

  intent_kind, intent_status, actor, signer,

  net_usd, gas_usd, motifs[], protocols[],

  classify_row_json, -- full WalletClassifyRowV4

  analysis_version

)

-- Counterparty edges (materialized from classified txs)

wallet_edges (

  chain_id, wallet_a, wallet_b, edge_kind, -- 'counterparty' | 'signer_of' | 'funds_to'

  tx_count, total_usd, last_block

)

-- Infrastructure fingerprint (controller/executor architecture)

wallet_infrastructure (

  chain_id, wallet_address,

  primary_signer, primary_actor, primary_tx_to,

  distinct_signers, distinct_actors,

  actor_ne_signer_pct, one_tx_per_block_pct

)

-- Analysis jobs

wallet_jobs (

  id, chain_id, address, status, -- queued|running|complete|failed

  from_block, to_block, tx_limit,

  progress_pct, error, created_at, completed_at

)

-- Wallet labels (internal + registry)

wallet_labels (

  chain_id, address, label, source, category, confidence

)

```

**Why Postgres first:** You need ACID job state, upserts on incremental sync, foreign keys to user accounts (future), and JSONB for flexible `profile_json` while the schema stabilizes.

### Analytics warehouse: ClickHouse

**Fact table at scale** — append-only classified tx rows across all wallets.

```sql

tx_facts (

  chain_id, tx_hash, block_number, block_timestamp,

  wallet_address, intent_kind, motifs, protocols,

  actor, signer, net_usd, gas_usd,

  mev_signals..., engine_version, ingested_at

)

ENGINE = MergeTree()

PARTITION BY toYYYYMM(block_timestamp)

ORDER BY (chain_id, wallet_address, block_number)

```

**Use ClickHouse for:**

- Wallet discovery / search ("find wallets matching pattern X")

- Time-series dashboards (txs/day, intent mix over time)

- Cohort analytics (all liquidation bots on Aave in Q2)

- Similar-wallet feature queries at scale

**Defer ClickHouse to Phase 2** if wallet count < ~10k and tx facts < ~50M rows — Postgres with partitioning handles early scale. Design the `tx_facts` schema now so migration is mechanical.

### Cache + queue: Redis

- Hot wallet profile cache (TTL 5–60 min depending on activity)

- Job queue (`wallet:analyze:{address}`)

- Rate limiting for API

- Pub/sub for job progress WebSocket feeds

### Object storage: S3 / Cloudflare R2

Replace production reliance on `.paralens_data/`:

```

s3://paralens/

  l0/{chain}/{tx_hash}/tx.json

  l0/{chain}/{tx_hash}/trace.json

  analysis/{chain}/{tx_hash}/v{classifier_version}.json

  reports/{chain}/{wallet}/{generated_at}/

```

Local `.paralens_data/` remains for dev/offline/corpus fixtures.

### Optional: pgvector in Postgres

For "similar wallets" without standing up a separate vector DB:

- Store a normalized feature vector per wallet (~50–100 dims)

- Cosine similarity via `pgvector` extension

- Good enough for v1; upgrade to dedicated vector store only if search latency degrades

### What NOT to use (yet)

| Database | Why skip for now |

|----------|------------------|

| Neo4j | Counterparty graphs are 1–2 hop for v1; Postgres adjacency tables suffice |

| MongoDB | You already have strong Rust + serde types; JSONB in Postgres is enough |

| Elasticsearch | ClickHouse covers search/aggregate; ES adds ops burden |

| SQLite | Fine for single-node dev; not for multi-tenant API |

---

## 5. Ingestion & Processing Pipeline

### Two-speed architecture

```mermaid

sequenceDiagram

    participant API

    participant Queue

    participant Indexer

    participant Classifier

    participant WalletEngine

    participant DB

    API->>Queue: POST /wallets/{addr}/analyze

    Queue->>Indexer: HyperSync wallet index

    Indexer->>DB: upsert wallet_transactions (hashes only)

    loop each unclassified tx

        Classifier->>Classifier: analyze_transaction (L0-L6)

        Classifier->>DB: write tx_facts + classify_row

    end

    WalletEngine->>WalletEngine: L7-L9 replay + patterns

    WalletEngine->>DB: materialize wallet profile

    API->>DB: GET /wallets/{addr}/profile

```

### Incremental sync (must-have)

Current `fetch_wallet` re-classifies everything. Production needs:

1. **Index delta:** HyperSync from `last_classified_block + 1`

2. **Classify only new txs** (skip if `analysis_version` matches current)

3. **Incremental replay:** Append to position accounting state from checkpoint

4. **Re-materialize profile:** Cheap aggregate refresh, not full re-classify

### Job model

| Job type | Trigger | Duration |

|----------|---------|----------|

| `wallet.bootstrap` | First request for address | Minutes (1000 txs) |

| `wallet.sync` | Cron / webhook on new activity | Seconds |

| `wallet.deep` | Analyst request, full history | Hours |

| `tx.backfill` | New classifier version | Batch, off-peak |

### Classifier version invalidation

When L5 grammar changes (like your recent `grammar.rs` work):

- Bump `classifier_version`

- Mark affected txs stale

- Re-classify stale txs in background

- Re-run L7–L9 only (L0 cache unchanged)

---

## 6. Pattern Detection Library

Patterns are the bridge from tx classification to wallet meaning. Build a versioned pattern registry analogous to L5 grammar rules.

### Tier 1 — Already prototyped (promote to L8)

| Pattern ID | Signal | Source today |

|------------|--------|--------------|

| `P001_intent_ngram` | Repeated intent sequences (bigrams/trigrams) | `intent_sequences()` |

| `P002_burst_cluster` | ≥N txs within M blocks | `burst_clusters()` |

| `P003_token_carry` | Output token of tx N → input of tx N+1 | `token_continuity` |

| `P004_episode_proximity` | Txs within 12 blocks, shared protocols | `activity_episodes()` |

| `P005_actor_signer_split` | Controller/executor architecture | `actor_ne_signer_pct` |

| `P006_one_per_block` | MEV cadence fingerprint | `one_tx_per_block_pct` |

| `P007_protocol_affinity` | Top protocol pairs, router preference | `protocol_analysis()` |

| `P008_mev_structural` | Cyclic/closed flow, flash loan rate | `mev_signals()` |

| `P009_exploit_fingerprint` | Large ETH hops, flagged counterparties | `exploit_signals()` |

### Tier 2 — Must build

| Pattern ID | Signal | Value |

|------------|--------|-------|

| `P010_causal_episode` | Token continuity + shared actor + ≤K blocks → linked strategy | Fixes proximity-only episodes |

| `P011_signer_cluster` | Same signer controls multiple wallet addresses | Operator detection |

| `P012_contract_lineage` | CREATE2 / factory-deployed executors | Bot infrastructure |

| `P013_funding_tree` | ETH/USDC inflow sources (1–3 hops) | Exploit tracing |

| `P014_settlement_asset` | Dominant inventory token (WETH, USDC, ETH) | Strategy classification |

| `P015_gas_efficiency` | net_usd / gas_usd ratio distribution | MEV profitability |

| `P016_revert_hunting` | High revert rate + success bursts | Searcher competition |

| `P017_protocol_specialization` | >70% activity on one protocol | Liquidator/borrower profiles |

| `P018_time_of_day` | UTC hour concentration | Bot vs human |

| `P019_flash_loan_dependency` | Capital structure (% txs flash-funded) | Arb vs inventory trader |

### Tier 3 — Graph / cluster (Phase 3)

| Pattern ID | Signal |

|------------|--------|

| `P020_shared_infrastructure` | Same tx.to, same router, same signer set |

| `P021_funds_correlation` | Co-movement of balances across wallets |

| `P022_nickname_cluster` | Etherscan/Nansen label overlap |

Each pattern returns:

```rust

struct PatternMatch {

    pattern_id: &'static str,

    version: u32,

    confidence: f64,

    evidence: Vec<String>,

    tx_hashes: Vec<B256>, // supporting txs

    blocks: (u64, u64), // time range

}

```

---

## 7. Wallet Classification Taxonomy

Formalize `WalletKind` (parallel to `IntentKind`):

```rust

pub enum WalletKind {

    // MEV

    MeVSearcherArbitrage,

    MeVSearcherLiquidation,

    MeVSearcherAggregatorRouter,

    MeVSearcherJit, // future

    MeVSearcherSandwich, // future

    // Trading

    RetailDiscretionary,

    ActiveTrader,

    SmartMoney, // requires PnL track record

    TokenSniper,

    AirdropFarmer,

    // Infrastructure

    ProtocolTreasury,

    MarketMaker,

    BridgeRelayer,

    MultisigOps,

    ExchangeHotWallet,

    // Risk

    ExploitDrainer,

    MixerAdjacent,

    ScamDeployer,

    // DeFi

    DefiPowerUser,

    YieldFarmer,

    LeverageLooping,

    // Catch-all

    Mixed,

    Unknown,

}

```

### Classification model

Primary: **rule-based scorer v1** (migrate `score_archetypes()` from presentation → L9).

Secondary tags: multi-label (a wallet can be `MeVSearcherArbitrage` + `SmartMoney`).

Output shape (already good in your JSON):

```json

{

  "primary_kind": "MeVSearcherAggregatorRouter",

  "confidence_pct": 91,

  "supporting_evidence": ["82.8% AggregatedSwap", "99.5% actor≠signer"],

  "contradicting_evidence": [],

  "secondary_tags": ["HighFrequency", "MultiVenue"],

  "pattern_matches": ["P005", "P006", "P007"]

}

```

### Hypothesis-first dossier (from your archetypes doc)

Every wallet report leads with a falsifiable hypothesis, then modules defend or weaken it. This is product differentiation vs Nansen/Arkham metric dumps.

---

## 8. API Endpoints (Highest Value)

Extend `server.rs` with a **stateful wallet service** (separate binary or same Axum app with Postgres pool). Transaction API stays stateless; wallet API owns the datastore.

### Tier 1 — Ship first (core product)

| Method | Path | Description |

|--------|------|-------------|

| `POST` | `/wallets/{address}/analyze` | Queue bootstrap/sync job; return `job_id` |

| `GET` | `/wallets/{address}/profile` | Headline: `WalletKind`, KPIs, observation window, top patterns |

| `GET` | `/wallets/{address}/transactions` | Paginated classified tx list (`WalletClassifyRow` projection) |

| `GET` | `/wallets/jobs/{job_id}` | Job status + progress |

| `GET` | `/wallets/{address}/summary` | Lightweight KPI-only (for widgets) |

### Tier 2 — Analyst workflows

| Method | Path | Description |

|--------|------|-------------|

| `GET` | `/wallets/{address}/episodes` | Multi-step strategy clusters |

| `GET` | `/wallets/{address}/patterns` | All `PatternMatch` with evidence |

| `GET` | `/wallets/{address}/economics` | PnL, gas efficiency, settlement asset |

| `GET` | `/wallets/{address}/counterparties` | Top addresses + edge weights |

| `GET` | `/wallets/{address}/protocols` | Protocol affinity matrix |

| `GET` | `/wallets/{address}/timeline` | Daily activity + intent mix time series |

| `GET` | `/wallets/{address}/report` | Full `WalletIntelReport` JSON (machine dossier) |

### Tier 3 — Discovery & monitoring

| Method | Path | Description |

|--------|------|-------------|

| `POST` | `/wallets/search` | Pattern-based discovery (ClickHouse) |

| `GET` | `/wallets/{address}/similar` | Feature-vector similarity |

| `POST` | `/wallets/{address}/watch` | Subscribe to new-activity alerts |

| `GET` | `/wallets/{address}/diff` | Profile change since timestamp |

### Response contract: `WalletProfile` (sketch)

```json

{

  "schema_version": 1,

  "chain": { "id": 1, "name": "ethereum" },

  "address": "0xbdb3...",

  "classification": {

    "primary_kind": "MeVSearcherAggregatorRouter",

    "confidence_pct": 91,

    "hypothesis": "Automated cross-DEX arbitrage via aggregator routing",

    "evidence": ["..."],

    "contradictions": []

  },

  "observation": {

    "tx_count": 1000,

    "period_start": "2026-04-23",

    "period_end": "2026-06-11",

    "coverage_pct": 100

  },

  "kpis": { "...": "same as wallet_intel.json today" },

  "economics": {

    "realized_usd": "$12,450",

    "unrealized_usd": "$3,200",

    "gas_efficiency": 4.2,

    "settlement_asset": "WETH"

  },

  "top_patterns": ["P005", "P006", "P007"],

  "data_quality": { "classified_pct": 100, "unpriced_pct": 2.1 }

}

```

### Auth & billing hooks

- `x-api-key` middleware (already TODO'd in transaction server)

- Wallet analyze is **async + metered** (tx count × trace cost)

- Rate limit: bootstrap max 10k txs/request on free tier

---

## 9. Modular Report System

From `docs/v4/wallet_archtypes_report.md` — implement as engine-driven modules, not LLM-first:

```rust

trait WalletReportModule {

    fn applicable(profile: &WalletProfile) -> bool;

    fn priority(profile: &WalletProfile) -> u8;

    fn render(ctx: &WalletReportContext) -> ReportSection;

}

```

| Module | Applicable when |

|--------|-----------------|

| `ExecutiveSummary` | Always |

| `MevInfrastructure` | `MeV*` kinds or P005+P006 |

| `ArbitragePattern` | `Arbitrage` intent > 20% |

| `LiquidationAnalysis` | `Liquidation` intent > 10% |

| `SwapRouting` | `AggregatedSwap` > 50% |

| `ExploitAssessment` | flagged or P009 |

| `SmartMoneyPerformance` | positive realized PnL + conviction signals |

| `CounterpartyGraph` | >5 distinct counterparties |

| `AnomalyDetection` | statistical outliers in cadence/value |

| `OpenQuestions` | confidence < 70% or high contradiction count |

LLM (`ai_analyst_prompt.md`) consumes pre-digested engine output — **never raw traces**.

---

## 10. Testing: Wallet Corpus

Extend THE RULE to wallet scope:

```

tests/wallet_corpus/

  manifest.md

  invariants.rs # W1–W10 wallet-level invariants

  main.rs

  mev/jared_funder/

    rows.json # committed WalletClassifyRowV4[]

    expected.json # primary_kind, patterns, kpis thresholds

  exploit/btc_turk/

    rows.json

    expected.json

```

Example invariants:

- **W1:** Chronological replay is order-preserving by block

- **W2:** `episode.tx_hashes` ⊆ classified tx set

- **W3:** Archetype confidence ∈ [0, 100]

- **W4:** MEV searcher with >90% actor≠signer must not classify as Retail

- **W5:** Portfolio PnL replay is deterministic given same rows + prices

- **W6:** Incremental sync produces identical profile to full replay

Seed corpus from existing `tmp/` wallets you've already analyzed (jared_funder, btc_turk, 0xbdb3, etc.).

---

## 11. What To Build — Work Breakdown

### Phase 0 — Engine extraction (2–3 weeks)

| # | Task | Outcome |

|---|------|---------|

| 0.1 | Create `src/l7_replay/`, `l8_patterns/`, `l9_wallet/` | Proper module boundaries |

| 0.2 | Move logic from `wallet_intel.rs` → L8/L9 | Presentation becomes thin |

| 0.3 | Define `WalletAnalysis`, `WalletKind`, `PatternMatch` types | Stable API contract |

| 0.4 | `analyze_wallet()` entry point in `src/wallet_analysis.rs` | Single orchestration fn |

| 0.5 | Unit tests per pattern + 5 wallet corpus fixtures | Regression safety |

### Phase 1 — Storage + async API (3–4 weeks)

| # | Task | Outcome |

|---|------|---------|

| 1.1 | Postgres schema + migrations (`sqlx`) | Persistent wallet state |

| 1.2 | Redis job queue (`wallet_jobs`) | Async analyze |

| 1.3 | S3 adapter for L0 artifacts (prod) | Durable cache |

| 1.4 | `wallet-server` binary with Tier 1 endpoints | Product MVP |

| 1.5 | Incremental sync in HyperSync indexer | Don't re-classify everything |

| 1.6 | Wire `position_accounting` fully into L10 | Real multi-tx PnL |

### Phase 2 — Patterns + discovery (4–6 weeks)

| # | Task | Outcome |

|---|------|---------|

| 2.1 | Causal episodes (P010) | Better strategy reconstruction |

| 2.2 | Signer cluster detection (P011) | Operator linking |

| 2.3 | ClickHouse `tx_facts` pipeline | Search at scale |

| 2.4 | `POST /wallets/search` | Pattern-based discovery |

| 2.5 | `GET /wallets/{addr}/similar` | pgvector similarity |

| 2.6 | Report modules per archetype | Dossier product |

### Phase 3 — Intelligence platform (ongoing)

| # | Task | Outcome |

|---|------|---------|

| 3.1 | Watchlists + webhooks | Monitoring product |

| 3.2 | Profile diff / change detection | "What changed" alerts |

| 3.3 | Multi-wallet cluster entity resolution | "Same operator" graph |

| 3.4 | Cross-chain wallet linking | L2/sidechain expansion |

| 3.5 | Embedding-based archetype classifier | ML upgrade from rules |

---

## 12. Infrastructure Topology

```

┌─────────────────────────────────────────────────────────┐

│ Railway / Fly / K8s │

│ ┌──────────────┐ ┌──────────────┐ ┌──────────────┐ │

│ │ tx-server │ │ wallet-server│ │ wallet-worker│ │

│ │ (stateless) │ │ (API + jobs) │ │ (classifier) │ │

│ └──────┬───────┘ └──────┬───────┘ └──────┬───────┘ │

└─────────┼─────────────────┼─────────────────┼──────────┘

          │ │ │

     QuickNode Postgres Redis

     (trace RPC) ClickHouse S3/R2

          │ │ │

     HyperSync ──────────────┴─────────────────┘

     (wallet index)

```

- **tx-server:** existing, keep stateless for low-latency single-tx

- **wallet-worker:** horizontally scalable; each worker pulls jobs, classifies txs, runs L7–L9

- **wallet-server:** serves cached profiles from Postgres; never blocks on 1000-tx classify

---

## 13. Key Design Decisions

| Decision | Recommendation | Rationale |

|----------|----------------|-----------|

| Sync vs async API | Async analyze, sync profile read | 1000 txs × trace = minutes |

| Postgres vs ClickHouse first | Postgres first | <10k wallets; add CH when search hurts |

| File cache vs S3 | S3 prod, `.paralens_data` dev | Railway ephemeral FS |

| Rules vs ML classifier | Rules v1, features → ML v2 | Interpretability + corpus tests |

| Episode model | Upgrade proximity → causal | Your analysts already hit this limit |

| Separate wallet server | Yes | Different scaling, state, cost profile |

| Reuse HyperSync in API | Yes | Already in `fetch_wallet`; tx-server correctly avoids it |

---

## 14. Success Metrics

| Metric | Target (6 months) |

|--------|-------------------|

| Wallet bootstrap p50 latency | < 3 min for 1k txs (cached L0) |

| Profile cache hit rate | > 90% |

| Archetype accuracy (manual eval set) | > 85% on 50 labeled wallets |

| Corpus coverage | ≥ 20 wallet fixtures, all green |

| API endpoints live | Tier 1 + Tier 2 |

| Incremental sync correctness | 100% match vs full replay (corpus W6) |

---

## 15. Immediate Next Steps

1. **Create `src/l9_wallet/`** — extract `score_archetypes()` and KPI builders from `wallet_intel.rs`

2. **Define `WalletKind` enum** — mirror the taxonomy in `wallet_archtypes_report.md`

3. **Mint 5 wallet corpus fixtures** from existing `tmp/` runs (jared_funder, btc_turk, 0xbdb3, retail, treasury)

4. **Postgres schema draft** — `wallets`, `wallet_transactions`, `wallet_jobs`

5. **Spec `WalletProfile` JSON schema** — version 1, align with existing `wallet_intel.json`

6. **Split server** — `wallet-server` binary with `POST /wallets/{address}/analyze` + `GET /profile`

---

The transaction engine is the microscope. The wallet engine is the intelligence product — pattern composition, economic replay, actor classification, and API access. You already have ~60% of the analytics logic in presentation code; the work is promoting it to a versioned engine layer, backing it with the right storage topology, and exposing it through async wallet endpoints.