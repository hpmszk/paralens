---
name: 24h Smart Money Pipeline
overview: Build a rolling 24-hour Ethereum mainnet ingestion and classification pipeline that runs full L0–L6 on every transaction using HyperSync bulk streams (not per-tx RPC), persists structured facts to an analytics warehouse, and materializes wallet-level Smart Money profiles on top of the existing engine.
todos:
  - id: chain-queries
    content: Add chain_tx_index_query + chain_enrichment_query to wallet_query.rs; generalize hypersync chain_prefetch + chain chunk manifests in DataStore
    status: pending
  - id: chain-worker
    content: "Build chain_worker bin: claim block ranges, HyperSync L0 prefetch to S3, emit classify queue; add chain_cursors + chain_chunks Postgres migrations"
    status: pending
  - id: batch-classify
    content: Wire batch classify loop using classify_transaction with conditional prestate RPC gating; persist to tx_outcomes + classifier_version invalidation
    status: pending
  - id: clickhouse-sink
    content: Add ClickHouse tx_facts schema + Rust batch sink; map WalletClassifyRowV4 hot columns
    status: pending
  - id: wallet-engine-l7-l9
    content: Extract wallet_intel.rs into l7_replay/l8_patterns/l9_wallet; define WalletAnalysis, WalletKind, analyze_wallet() entry point
    status: pending
  - id: wallet-materializer
    content: Build 24h wallet universe extraction + incremental profile materialization into Postgres wallets table with feature vectors
    status: pending
  - id: smart-wallet-api
    content: "Add wallet-server endpoints: /profile, /transactions, /leaderboard, /search; wire to ClickHouse + Postgres"
    status: pending
  - id: rolling-orchestrator
    content: "Build 24h rolling orchestrator: chunk enqueue, TTL, wallet refresh cron; target <30min classify lag"
    status: pending
  - id: corpus
    content: Add chain block-range fixtures (corpus/chain/) + 5 wallet corpus fixtures with W1-W6 invariants
    status: pending
isProject: false
---

# 24h Mainnet → Smart Money Intelligence Pipeline

## Where ParaLens stands today

The transaction engine is production-grade; the wallet layer is strong but **CLI/report-centric**, not a durable platform.

| Capability | Status | Key files |
|---|---|---|
| L0–L6 per-tx analysis | Shipped, corpus-tested | [`crates/core/src/analysis.rs`](crates/core/src/analysis.rs) |
| Bulk L0 via HyperSync (wallet-scoped) | Shipped | [`hypersync.rs`](crates/core/src/reconstruction/ingestion/hypersync.rs) `prefetch` + `ingest_chunk` |
| Headless classify + 85-col row | Shipped | [`crates/wallet/src/classify.rs`](crates/wallet/src/classify.rs), [`intel_row.rs`](crates/wallet/src/presentation/intel_row.rs) |
| Wallet intel aggregation | Shipped (presentation) | [`wallet_intel.rs`](crates/wallet/src/presentation/report/wallet_intel.rs) — 6 archetypes, MEV, episodes, PnL |
| L0 Parquet cache (local/S3) | Shipped | [`crates/core/src/datastore/`](crates/core/src/datastore/) |
| Postgres tx outcomes + replay | Partially wired | [`persistence/mod.rs`](crates/wallet/src/persistence/mod.rs), migrations in [`crates/wallet/migrations/`](crates/wallet/migrations/) |
| Protocol smart-money ranking | Shipped (protocol-scoped) | [`smart_money.rs`](crates/protocol/src/protocol/smart_money.rs) |
| Chain-wide block ingestion | **Missing** | Only wallet/protocol queries in [`wallet_query.rs`](crates/core/src/wallet_query.rs) |
| Wallet engine (L7–L9) | **Missing** | Planned in [`docs/WALLET_API.md`](docs/WALLET_API.md), not implemented |
| Analytics warehouse | **Missing** | No ClickHouse; Postgres tables exist but `wallet_runs` is unused |
| Wallet HTTP API | **Missing** | Server is tx-only: [`apps/server/src/bin/server.rs`](apps/server/src/bin/server.rs) |

**Your competitive advantage is already in the row schema.** `WalletClassifyRowV4` carries intent, motifs, actor/signer split, structural profit, realized PnL, behavioral tags, protocols — the raw material for Smart Money, MEV intel, and the AI training dataset.

---

## Scale reality check (24h Ethereum mainnet)

| Dimension | Estimate |
|---|---|
| Blocks/day | ~7,200 (12s) |
| Transactions/day | ~1.0–1.5M |
| L0 source | HyperSync `JoinAll` bulk stream (tx + logs + traces + blocks per chunk) — **not** per-tx `debug_traceTransaction` |
| Conditional RPC | `prestateTracer` only when L6 flags fee-on-transfer/rebase risk (~low single-digit % of txs) |
| L1–L6 CPU | ~30–80ms/tx → ~10–30 worker-hours/day with 8–16 parallel block-range workers |
| L0 storage (Parquet/S3) | ~50–150 GB/day compressed (traces dominate) |
| Fact storage (ClickHouse) | ~5–15 GB/day (projected columns from `WalletClassifyRowV4`) |

Full L0–L6 on every txn is feasible **because ParaLens already designed L0 as a bulk HyperSync seam**, not an RPC loop. The work is generalizing that seam from wallet-scoped to chain-scoped and building the worker + warehouse layer around it.

---

## Target architecture

```mermaid
flowchart TB
    subgraph ingest [Phase1_ChainIngestion]
        HS[HyperSync block_range stream]
        Chunk[Parquet L0 chunks S3]
        Cursor[chain_cursor Postgres]
    end

    subgraph classify [Phase2_BatchClassify]
        Worker[chain_worker N parallel]
        AT[analyze_transaction L0-L6]
        Row[WalletClassifyRowV4]
        Prestate[conditional prestate RPC]
    end

    subgraph store [Phase3_AnalyticsStore]
        CH[(ClickHouse tx_facts)]
        PG[(Postgres tx_outcomes wallets)]
        S3[(S3 L0 artifacts)]
    end

    subgraph wallet [Phase4_WalletEngine]
        L7[L7 Replay timeline]
        L8[L8 Patterns]
        L9[L9 WalletKind classifier]
        Profile[WalletProfile materialized]
    end

    subgraph api [Phase5_Product]
        API[Smart Wallet API]
        Search[wallet search and alerts]
    end

    HS --> Chunk
    Chunk --> Worker
    Worker --> AT
    AT --> Row
    AT -.->|only if needed| Prestate
    Row --> CH
    Row --> PG
    Chunk --> S3
    CH --> L7
    PG --> L7
    L7 --> L8 --> L9 --> Profile
    Profile --> API
    CH --> Search
```

---

## Phase 1 — Chain-wide L0 ingestion (foundation)

**Goal:** Stream every mainnet tx in a rolling 24h window through HyperSync, persist L0 offline, zero per-tx trace RPC.

### 1.1 Add chain block-range query builders

Extend [`crates/core/src/wallet_query.rs`](crates/core/src/wallet_query.rs):

```rust
// New queries (mirror existing enrichment field sets)
pub fn chain_tx_index_query(from_block, to_block_excl) -> Query
// tx hash + block metadata only — fast cursor advancement

pub fn chain_enrichment_query(from_block, to_block_excl) -> Query
// JoinAll: blocks + full tx fields + logs + traces (same as wallet_enrichment_query but NO address filter)
```

`traces_for_block_range_query` already exists (line 222) but lacks tx+log join — the new `chain_enrichment_query` is the production path.

### 1.2 Generalize HyperSync prefetch from wallet → chain

In [`hypersync.rs`](crates/core/src/reconstruction/ingestion/hypersync.rs), extract a `chain_prefetch(store, from_block, to_block_excl)` alongside existing `prefetch(addresses, …)`:

- Reuse `ingest_chunk` (already builds per-tx `TxEnrichment` from bulk data)
- New DataStore manifest kind: `chain_enrichment` keyed by `(chain_id, from_block, to_block_excl)` instead of wallet address
- Chunk size: **~100 blocks** (~1,500–2,500 txs) — tunable; matches HyperSync stream backpressure

### 1.3 Chain cursor + job orchestration

New Postgres tables (extend [`crates/wallet/migrations/`](crates/wallet/migrations/)):

```sql
chain_cursors (chain_id, window_kind, tip_block, classified_through_block, l0_through_block, updated_at)
chain_chunks (chain_id, from_block, to_block_excl, status, tx_count, query_id, error, completed_at)
```

Wire `wallet_runs` (already migrated, never written) for operational visibility.

### 1.4 New worker binary: `chain_worker`

`apps/cli/src/bin/chain_worker.rs` (or `apps/worker/` crate):

1. Claim a block range from `chain_chunks` (status `queued`)
2. `HyperSyncProvider::chain_prefetch` → Parquet to S3 via existing `DataStore`
3. Emit tx hash list for downstream classify queue
4. Mark chunk `l0_complete`

**Rolling 24h logic:** cron/orchestrator computes `tip_block - 7200` as `from_block`, creates ~72 chunk jobs, retires facts older than 24h from hot ClickHouse partitions (cold archive to S3).

---

## Phase 2 — Full L0–L6 batch classification (every txn)

**Goal:** Classify every tx in ingested chunks; aggressively minimize RPC.

### 2.1 Classification loop (reuse existing code)

Per chunk worker:

1. Load cached Parquet chunk offline (`HyperSyncProvider::in_memory` + `ingest_chunk`)
2. For each tx in block order: call [`classify_transaction`](crates/wallet/src/classify.rs) — already wraps `analyze_transaction` + `wallet_classify_row_v4`
3. **RPC policy (your requirement):**
   - L0: served from ingested chunk (0 RPC)
   - Block timestamps: batch `fetch_block_timestamps` once per chunk
   - Prestate: **skip by default**; call `fetch_prestate_diff` only when analysis emits fee-on-transfer/rebase warning (gate in `classify.rs`)
   - Pricing: registry + log-derived pool state at block (no extra RPC when HyperSync logs present)
4. Persist `ReplayRecord` → `tx_outcomes` via existing [`Persistence::persist_replay_record`](crates/wallet/src/persistence/mod.rs)
5. Bump `classifier_version` on engine changes; stale rows re-queued (L0 cache unchanged)

### 2.2 Throughput controls

- Parallelism = N `chain_worker` instances each owning disjoint block ranges
- In-process concurrency within a chunk: sequential L1–L6 (deterministic), but multiple chunks in parallel
- `classified_cache.jsonl` pattern from [`fetch_wallet.rs`](apps/cli/src/bin/fetch_wallet.rs) promoted to Postgres/ClickHouse upsert on `(chain_id, tx_hash, classifier_version)`

### 2.3 Corpus extension (THE RULE)

Add `crates/core/tests/corpus/chain/` with 3–5 **block-range micro-fixtures** (10–50 txs each) committed as Parquet chunks + expected classify rows. Guards:

- Every tx in chunk gets an intent
- Global invariants G1–G10 still hold per tx
- Chunk replay is deterministic offline

---

## Phase 3 — Analytics database (the "priceless dataset")

**Goal:** Queryable structured facts at chain scale.

### 3.1 ClickHouse `tx_facts` (OLAP primary)

Schema derived from `WalletClassifyRowV4` hot columns (not full 85-col JSON blob):

```sql
tx_facts (
  chain_id UInt32,
  tx_hash FixedString(66),
  block_number UInt64,
  block_timestamp DateTime,
  signer FixedString(42),
  actor FixedString(42),
  intent_kind LowCardinality(String),
  intent_status LowCardinality(String),
  primary_motifs Array(String),
  behavioral_tags Array(String),
  protocols Array(String),
  net_usd Nullable(Float64),
  realized_pnl_usd Nullable(Float64),
  structural_profit_usd Nullable(Float64),
  fee_usd Float64,
  actor_ne_signer UInt8,
  has_flash_loan UInt8,
  has_cyclic_arbitrage UInt8,
  classifier_version UInt32,
  ingested_at DateTime
)
ENGINE = MergeTree()
PARTITION BY toYYYYMMDD(block_timestamp)
ORDER BY (chain_id, block_number, tx_index)
TTL block_timestamp + INTERVAL 7 DAY  -- hot window; S3 holds cold L0
```

Rust sink: new `crates/wallet/src/sink/clickhouse.rs` using `clickhouse` crate; batch insert per classified chunk (10k rows/batch).

### 3.2 Postgres (OLTP + wallet entities)

Extend migrations:

```sql
wallets (chain_id, address, primary_kind, confidence, tags[], tx_count_24h,
         realized_pnl_24h, profile_json, feature_vector, updated_at)
wallet_edges (chain_id, wallet_a, wallet_b, edge_kind, tx_count, total_usd, last_block)
wallet_jobs (id, chain_id, address, status, progress, …)  -- from WALLET_API.md
```

Postgres holds **materialized wallet profiles** and job state; ClickHouse holds **tx-level facts** for discovery/search.

### 3.3 Object storage layout (production)

```
s3://paralens/
  l0/{chain}/chunks/{from}_{to}/blocks|transactions|logs|traces.parquet
  analysis/{chain}/{classifier_version}/{tx_hash}.json  -- optional full TxReport
```

Local `.paralens_data/` remains dev/corpus only.

---

## Phase 4 — Wallet engine L7–L9 (Smart Money classification)

**Goal:** Promote [`wallet_intel.rs`](crates/wallet/src/presentation/report/wallet_intel.rs) from presentation to a versioned engine; produce `WalletAnalysis` per address.

### 4.1 New modules in `crates/wallet/`

| Module | Extracted from | Output |
|---|---|---|
| `l7_replay/` | chronological ordering + block continuity | `WalletTimeline` |
| `l8_patterns/` | `score_archetypes`, episodes, intent_sequences, token_continuity, mev_signals | `Vec<PatternMatch>` |
| `l9_wallet/` | archetype scorer + new `WalletKind` enum | `WalletProfile` |
| `l10_economics/` | wraps `position_accounting` replay | `WalletEconomics` (realized/unrealized sellable) |

Entry point:

```rust
pub async fn analyze_wallet(
  facts: &[WalletClassifyRowV4],
  records: &[ReplayRecord],
  opts: WalletAnalyzeOptions,
) -> WalletAnalysis
```

Presentation (`wallet_intel.rs`, dashboards) becomes a thin renderer over `WalletAnalysis`.

### 4.2 Wallet materialization pipeline

After each 24h classify pass:

1. **Extract wallet universe** from `tx_facts`: all distinct `signer` + `actor` where `actor_ne_signer` or meaningful `net_usd`
2. **Incremental profile build:** for wallets with new txs since `last_profile_at`, pull their 24h facts from ClickHouse, run `analyze_wallet`
3. **Feature vector** (~50 dims): intent mix %, MEV signal rates, protocol affinity, gas efficiency, profitability — store in Postgres for similarity
4. **Similar wallets:** pgvector cosine on feature vector (v1); upgrade later

### 4.3 Smart Money ranking (chain-wide, not protocol-scoped)

Extend [`smart_money.rs`](crates/protocol/src/smart_money.rs) pattern to chain grain:

- Rank by `unrealized_pnl_for_account_sellable` + realized PnL (haircut from [`haircut.rs`](crates/wallet/src/position_accounting/haircut.rs))
- Exclude `flagged` + `is_infrastructure_address` + block builders
- Output: top wallets with `WalletKind`, 24h stats, current behavior diff vs prior 24h

### 4.4 Wallet corpus (THE RULE at wallet scope)

`crates/wallet/tests/wallet_corpus/` — seed from existing `tmp/` investigations (jared_funder, btc_turk, etc.):

- Invariants W1–W6 from [`WALLET_API.md`](docs/WALLET_API.md)
- Archetype confidence bounds, MEV searcher ≠ retail when actor≠signer >90%

---

## Phase 5 — Product API (Smart Wallet API v1)

Extend [`apps/server`](apps/server/) or add `apps/wallet-server/`:

| Endpoint | Source |
|---|---|
| `GET /wallets/{addr}/profile` | Postgres `wallets.profile_json` |
| `GET /wallets/{addr}/transactions` | ClickHouse `tx_facts` paginated |
| `GET /wallets/{addr}/economics` | L10 replay from `tx_outcomes` |
| `GET /wallets/leaderboard?window=24h` | ClickHouse aggregate + Postgres profiles |
| `POST /wallets/search` | ClickHouse pattern query (intent mix, MEV flags, min PnL) |
| `GET /wallets/{addr}/diff?since=` | Profile snapshot diff (Phase 5b) |

Async analyze (`POST /wallets/{addr}/analyze`) queues a deep-history job via `wallet_jobs` — the 24h pipeline handles the hot path; on-demand handles analyst drill-down.

---

## Phase 6 — Rolling 24h orchestrator

```mermaid
sequenceDiagram
    participant Cron
    participant Orchestrator
    participant ChainWorker
    participant ClickHouse
    participant WalletMaterializer
    participant API

    Cron->>Orchestrator: every 5min tick
    Orchestrator->>Orchestrator: tip_block - 7200 = window
    Orchestrator->>ChainWorker: enqueue new block chunks
    ChainWorker->>ChainWorker: HyperSync L0 + classify
    ChainWorker->>ClickHouse: batch insert tx_facts
    Orchestrator->>WalletMaterializer: wallets with new txs
    WalletMaterializer->>API: upsert profiles
```

Orchestrator: lightweight Rust bin or Temporal/cron shell script calling `chain_worker --claim`.

**Latency target:** new blocks classified within ~15–30 min of finality (8 workers, cached L0).

---

## What this dataset enables (mapped to your product ranking)

| Product | Enabled by | Phase |
|---|---|---|
| **Smart Money Intelligence** | `tx_facts` + `WalletKind` + sellable PnL + 24h leaderboard | 4–5 |
| **Wallet Behavior Intelligence** | Archetype hypotheses + protocol affinity + feature vectors | 4 |
| **Alpha / behavior change alerts** | 24h rolling diff on `WalletProfile` | 5b |
| **MEV Intelligence** | `has_cyclic_arbitrage`, route motifs, searcher actor attribution in `tx_facts` | 2–3 |
| **Protocol Risk Intelligence** | Morpho health series (existing ROADMAP P3) layered on same `tx_facts` | parallel track |
| **AI Training Dataset** | `(raw L0, intent, actor, profit, TVFG path)` pairs at scale | 2–3 (export job) |

---

## Implementation sequence (recommended)

```mermaid
gantt
    title Build sequence
    dateFormat YYYY-MM-DD
    section Foundation
    Chain queries plus chain_prefetch     :a1, 2026-07-14, 5d
    chain_worker plus cursor tables       :a2, after a1, 5d
    section Classify
    Batch classify plus RPC gating        :b1, after a2, 5d
    Chain corpus fixtures                 :b2, after b1, 3d
    section Warehouse
    ClickHouse tx_facts sink              :c1, after b1, 4d
    Postgres wallet tables                :c2, after c1, 3d
    section Intelligence
    L7-L9 wallet engine extraction        :d1, after c1, 10d
    Wallet materializer                   :d2, after d1, 5d
    section Product
    Leaderboard plus profile API          :e1, after d2, 7d
    Rolling orchestrator                  :e2, after e1, 3d
```

**First shippable milestone (2 weeks):** `chain_worker` classifies one 100-block slice end-to-end → ClickHouse rows queryable → manual wallet profile for top signers.

**Second milestone (4 weeks):** full rolling 24h loop green + `GET /wallets/leaderboard` + 5 wallet corpus fixtures.

---

## Infrastructure requirements

| Service | Role | Notes |
|---|---|---|
| HyperSync (Envio) | L0 bulk stream | `ENVIO_API_TOKEN`; paid tier for ~1.5M tx/day |
| QuickNode/archive RPC | Conditional prestate only | ~15 RPS cap sufficient with gating |
| S3/R2 | L0 Parquet + cold analysis | `PARALENS_STORAGE_BACKEND=s3` already supported |
| ClickHouse Cloud or self-hosted | `tx_facts` OLAP | New dependency |
| Postgres | Wallet profiles, jobs, cursors | `DATABASE_URL` already used |
| 8–16 CPU workers | `chain_worker` fleet | Railway/Fly/K8s; horizontally scaled |

---

## Key design decisions (locked to your choices)

1. **Full L0–L6 on every txn** — achieved via HyperSync bulk `JoinAll`, not per-tx RPC
2. **RPC only when needed** — prestate gated; no `debug_traceTransaction` in the hot path
3. **Rolling 24h** — ClickHouse hot partition + S3 cold L0; wallet profiles refreshed incrementally
4. **Reuse, don't rewrite** — `classify_transaction`, `WalletClassifyRowV4`, `DataStore`, `Persistence`, `build_wallet_intel` logic extracted not reimplemented
5. **Corpus grows** — block-range fixtures + wallet corpus before shipping ranking API

---

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| HyperSync rate/volume limits at 1.5M tx/day | Chunked streams (100 blocks); retry with backoff; Envio tier upgrade |
| Classify latency misses 24h window | Horizontal workers; skip prestate on first pass, backfill async |
| Storage cost | Parquet compression; TTL on ClickHouse; full L0 cold in S3 only |
| `wallet_intel.rs` extraction churn | Extract scoring to L9 first; presentation stays until corpus green |
| Phantom smart-money | Enforce sellability haircut (G3) in leaderboard; never rank on raw unrealized |
| Engine version drift | `classifier_version` on every row; stale re-classify job |
