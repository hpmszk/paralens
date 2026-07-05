# Morpho Intelligence Platform — Production Architecture

**Bloomberg for Morpho**: actor-attributed, market-resolved, trace-verified intelligence that subgraphs and Dune cannot produce. This design assumes the ParaLens engine (L0–L6 classification, Morpho event decoding, wallet cohorts, reconciliation, `ProtocolIntelReport`) already exists and must be wrapped in a production data platform.

---

## 0. North-star architecture

```mermaid
flowchart TB
  subgraph ingest["Ingestion (<5s target)"]
    HS[HyperSync / custom indexer]
    RPC[Archive RPC pool]
    Q[Kafka / NATS JetStream]
  end

  subgraph process["Processing"]
    CL[classifier workers - Rust]
    EN[enrichment + pricing]
    AGG[rollup + signal jobs]
  end

  subgraph store["Storage (7-day hot)"]
    CH[(ClickHouse - analytics)]
    PG[(Postgres - state + API)]
    R[(Redis - hot cache)]
    S3[(S3/R2 - L0 Parquet)]
  end

  subgraph serve["Query (<100ms)"]
    API[API + GraphQL]
    MV[precomputed rollups]
  end

  HS --> Q
  RPC --> Q
  Q --> CL --> EN --> CH
  EN --> PG
  AGG --> CH
  AGG --> PG
  API --> R
  API --> CH
  API --> PG
  CL --> S3
```

**Design principle:** separate the *truth path* (immutable classified events) from the *serving path* (pre-aggregated rollups). Dashboards never scan raw traces.

---

## 1. Ingestion layer

### 1.1 Blockchain indexing strategy

Morpho Blue is a **singleton** (`0xBBBB…EEFFCb`) with all markets keyed by `bytes32 marketId` in `topic1`. MetaMorpho vaults are separate contracts. Capture must be **log-union**, not `tx.to` only:

```
protocol_activity_query =
  (tx.to ∈ morpho_contracts) OR (log.address ∈ morpho_contracts)
```

This catches bundler/aggregator-routed traffic that direct-call indexing misses.

**Three ingestion modes:**

| Mode | Purpose | Latency |
|------|---------|---------|
| **Head** | Live blocks via HyperSync stream / websocket | <5s |
| **Tail** | Catch-up from last checkpoint | minutes |
| **Backfill** | Historical from deploy block | hours–days |

**Contract set (v1):**
- `morpho_blue` singleton
- `metamorpho` vault registry (top ~200 vaults, expand via factory `CreateMetaMorpho`)
- Oracle adapters (read-only, for stress context later)

### 1.2 RPC architecture

| Role | Provider | Usage |
|------|----------|-------|
| **Bulk L0** | HyperSync (Envio) | tx + trace + logs + block in one query |
| **Prestate** | QuickNode / Chainnodes archive | `prestateTracer` for L6 guardrail (~15% of txs) |
| **Pricing** | Alchemy/Infura | block-aligned USD quotes |
| **Truth** | Archive node | `balanceOf` reconciliation for top-N wallets |
| **Fallback** | Second RPC vendor | failover only |

RPC pool: round-robin with circuit breakers, per-method rate limits, response caching in S3 (schema v2 Parquet — already in ParaLens `DataStore`).

### 1.3 Historical backfill

```
Phase 1: HyperSync log-union index → tx hash list (cheap, parallel)
Phase 2: Classify workers consume hashes from Kafka (expensive, horizontal)
Phase 3: Rollup jobs materialize ClickHouse aggregates
```

Backfill is **idempotent**: each tx classified once, keyed by `(chain_id, tx_hash, classifier_version)`.

Checkpoint: `ingestion_checkpoints(chain_id, source, block_number, tx_index, updated_at)`.

### 1.4 Incremental sync

Every new block:
1. HyperSync `from_block = last_checkpoint + 1`
2. Emit `TxDiscovered` events to Kafka topic `morpho.tx.pending`
3. Classifier acks → `morpho.tx.classified`
4. Rollup consumer updates minute/hour buckets
5. Signal job runs on 1-min windows

Target: block finality + 2 blocks + classify p99 < 5s.

### 1.5 Reorg handling

Ethereum mainnet: assume ≤7-block reorgs rare but real.

```
Strategy: "late commit"
- Ingest with block_hash tagged
- Hold head events in 12-block buffer (Redis sorted set)
- On reorg: emit TxInvalidated for dropped block_hashes
- ClickHouse: ReplacingMergeTree(version) on events
- Postgres: soft-delete + replay from checkpoint
```

Idempotency key: `(chain_id, tx_hash, log_index, action_index)`.

### 1.6 Retry, queueing, checkpointing

| Component | Choice | Why |
|-----------|--------|-----|
| Queue | **NATS JetStream** (MVP) → Kafka (v2) | JetStream is ops-simple, durable, <$50/mo; Kafka when multi-tenant |
| Retry | Exponential backoff, max 5, DLQ topic | Poison txs don't block pipeline |
| Checkpoint | Postgres + S3 manifest | Survives worker restarts |
| Worker model | Rust binaries (existing `paralens` + `fetch_wallet` logic) | CPU-bound classification |

**Message schema (Avro/Protobuf):**
```protobuf
message TxDiscovered {
  uint64 chain_id = 1;
  bytes tx_hash = 2;
  uint64 block_number = 3;
  bytes block_hash = 4;
  string source = 5; // hypersync|backfill|reorg_replay
}
```

### 1.7 Streaming roadmap

| Phase | Capability |
|-------|------------|
| MVP | Poll HyperSync every block, micro-batch classify |
| v2 | HyperSync websocket + NATS fanout |
| v3 | In-process stream processing (Arroyo / RisingWave) on classified events |
| v4 | Webhook alerts (<30s) for risk signals |

### 1.8 Indexer comparison

| Approach | Pros | Cons | Verdict |
|----------|------|------|---------|
| **Custom (HyperSync + Rust)** | Full trace access, reuses ParaLens L0, bundler capture | You own ops | **MVP winner** — engine is the moat |
| **Subsquid** | Fast event indexing, GraphQL | No trace-level intent; custom processors still needed | Use for *event mirror* only, not primary |
| **Goldsky** | Managed pipelines, Mirror | Cost at scale; still no L4–L6 | Good for backup index, not core |
| **Self-hosted Erigon + custom** | No vendor lock | Heavy ops, slow to MVP | v2+ if cost forces |

**Recommendation:** Custom HyperSync indexer for discovery + ParaLens classifier workers. Optional Goldsky mirror of raw Morpho events as redundancy/audit trail.

---

## 2. Processing layer

### 2.1 Pipeline stages

```mermaid
flowchart LR
  A[Raw tx + trace] --> B[Normalize events]
  B --> C[L0-L6 classify]
  C --> D[Extract MorphoAction]
  D --> E[Price + USD]
  E --> F[Wallet attribution]
  F --> G[Cohort + archetype]
  G --> H[Market rollups]
  H --> I[Signals + anomalies]
```

| Stage | Input | Output | Batch vs stream |
|-------|-------|--------|-----------------|
| Normalize | HyperSync chunk | `morpho_actions[]` per tx | Stream per tx |
| Classify | L0 evidence | `intent`, `motifs`, `actor` | Stream (CPU-bound) |
| Enrich | Classified tx | `market_id`, `on_behalf`, `integrator` | Stream |
| Price | Token amounts @ block | `usd_value` | Stream w/ cache |
| Wallet state | Action stream | `wallet_market_state` delta | **Micro-batch 1 min** |
| Cohorts | 7d action history | `cohort`, `archetype` | **Batch hourly** |
| Market metrics | Actions | `market_snapshots` | **Batch 1 min** |
| Signals | Snapshots + baselines | `risk_signals` | **Batch 1 min** |

### 2.2 Event normalization

Canonical row: **`classified_actions`** (one row per Morpho leg, not per tx):

```sql
(chain_id, tx_hash, block_number, block_time, log_index, action_index,
 market_id, action_type, asset, amount_raw, amount_usd,
 signer, actor, on_behalf, receiver, liquidator,
 integrator, vault_address, intent, batch_parent,
 classifier_version, priced, reverted)
```

Batch txs split into legs (fixes "liquidation hidden in batch").

### 2.3 Enrichment

- **Market registry:** `CreateMarket` events → `market_id → (loan, collateral, lltv, oracle)`
- **Vault registry:** embedded + on-chain `MetaMorpho` factory
- **Entity labels:** internal + optional Nansen/Arkham API (cached 24h)
- **Integrator attribution:** `tx.to` if router registered; else first contract in trace matching integrator registry

### 2.4 Pricing pipeline

- Block-pinned quotes via `ETH_RPC_URL`
- Stablecoins: $1 pinned
- LSTs: Chainlink + pool implied
- Cache: Redis `price:{chain}:{asset}:{block}` TTL 7d
- Unpriced: store raw, flag `priced=false` (already in `DataQuality`)

### 2.5 Behavioral segmentation

Reuse ParaLens `cohort.rs` logic:
- `whale`, `retail`, `bot`, `liquidator`, `curator_allocator`, `leverage_farmer`, `infrastructure`

Computed **per signer per 7d window**, refreshed hourly.

### 2.6 Anomaly detection

Z-score vs rolling 30d baseline (existing `baseline.rs`):
- withdrawal velocity per market
- concentration (top1/top3 exit share)
- failed liquidation cluster
- new whale entry (first-time borrower >$X)

### 2.7 Batch vs streaming tradeoff

| Workload | Mode | Reason |
|----------|------|--------|
| Tx classification | Stream | Latency-sensitive, embarrassingly parallel |
| Market snapshots | Micro-batch 1m | Needs ordering per market |
| Cohort assignment | Batch hourly | Needs 7d context |
| Smart money scores | Batch daily | Expensive cross-wallet joins |
| Dashboard queries | Precomputed | <100ms requirement |

---

## 3. Storage layer

### 3.1 Technology map

| Store | Purpose | Retention | Query latency |
|-------|---------|-----------|---------------|
| **S3/R2** | L0 Parquet (tx, trace, prestate) | 7d hot, 90d cold optional | N/A (object) |
| **ClickHouse** | Analytics events + rollups | 7d TTL | 10–50ms |
| **PostgreSQL** | API state, checkpoints, customers, baselines | Persistent | 5–20ms |
| **Redis** | Hot cache, rate limits, 12-block reorg buffer | 7d | <1ms |
| **NATS JetStream** | Job queue | 24h | N/A |

**Not in MVP:** Iceberg, DuckDB (use for offline analyst notebooks only), TimescaleDB (ClickHouse covers time-series better at this scale), Elasticsearch (ClickHouse full-text is enough).

### 3.2 ClickHouse — primary analytics

**Why:** columnar, billion-row scans in ms, materialized views, TTL native, cheap at scale.

**Table: `classified_actions`** (source of truth for analytics)
```sql
CREATE TABLE classified_actions (
  chain_id UInt32,
  block_time DateTime64(3),
  block_number UInt64,
  tx_hash FixedString(66),
  market_id FixedString(66),
  action_type LowCardinality(String),  -- Supply|Borrow|Liquidate|...
  asset_address FixedString(42),
  amount_raw UInt256,
  amount_usd Nullable(Float64),
  signer FixedString(42),
  actor FixedString(42),
  on_behalf Nullable(FixedString(42)),
  vault_address Nullable(FixedString(42)),
  integrator Nullable(FixedString(42)),
  intent LowCardinality(String),
  cohort LowCardinality(String),
  reverted UInt8,
  classifier_version UInt16,
  ingest_version UInt64  -- for ReplacingMergeTree
)
ENGINE = ReplacingMergeTree(ingest_version)
PARTITION BY toYYYYMMDD(block_time)
ORDER BY (market_id, block_time, tx_hash, action_index)
TTL block_time + INTERVAL 7 DAY
SETTINGS index_granularity = 8192;
```

**Table: `market_snapshots_1m`** (precomputed for dashboards)
```sql
CREATE TABLE market_snapshots_1m (
  market_id FixedString(66),
  bucket DateTime,
  supply_usd Float64,
  borrow_usd Float64,
  withdraw_usd Float64,
  repay_usd Float64,
  liquidate_usd Float64,
  unique_users UInt32,
  top1_withdraw_share Float32,
  utilization_proxy Float32,  -- from indexed totals if available
  revert_rate Float32
)
ENGINE = SummingMergeTree()
PARTITION BY toYYYYMMDD(bucket)
ORDER BY (market_id, bucket)
TTL bucket + INTERVAL 7 DAY;
```

**Materialized view:** `classified_actions` → `market_snapshots_1m` (auto on insert).

**Compression:** ZSTD, expect ~10:1 on typed columns.

**Cost estimate:** ~50GB/week compressed at Morpho volume → **~$15–25/mo** on ClickHouse Cloud smallest tier, or **~$40/mo** self-hosted (Hetzner 64GB).

### 3.3 PostgreSQL — operational + API

**Why:** ACID, row-level security for multi-tenant, familiar ORM, small hot datasets.

**Schemas:**

```sql
-- Checkpoints
CREATE TABLE ingestion_checkpoints (
  chain_id INT PRIMARY KEY,
  last_finalized_block BIGINT NOT NULL,
  last_classified_block BIGINT NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL
);

-- Market registry (slow-changing)
CREATE TABLE markets (
  market_id BYTEA PRIMARY KEY,
  loan_token TEXT NOT NULL,
  collateral_token TEXT NOT NULL,
  lltv_bps INT NOT NULL,
  oracle TEXT,
  label TEXT,  -- "wstETH/USDC · 86%"
  created_block BIGINT,
  created_at TIMESTAMPTZ
);

-- Wallet rolling state (7d window, upserted)
CREATE TABLE wallet_market_state (
  chain_id INT,
  wallet TEXT,
  market_id BYTEA,
  supply_usd NUMERIC,
  borrow_usd NUMERIC,
  collateral_usd NUMERIC,
  last_action_at TIMESTAMPTZ,
  cohort TEXT,
  archetype TEXT,
  liquidation_risk_score REAL,
  PRIMARY KEY (chain_id, wallet, market_id)
);
CREATE INDEX ON wallet_market_state (market_id, borrow_usd DESC);
CREATE INDEX ON wallet_market_state (wallet);

-- Risk signals (alertable)
CREATE TABLE risk_signals (
  id UUID PRIMARY KEY,
  signal_type TEXT NOT NULL,
  severity TEXT NOT NULL,  -- info|warn|critical
  market_id BYTEA,
  wallet TEXT,
  message TEXT NOT NULL,
  metrics JSONB,
  detected_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ
);
CREATE INDEX ON risk_signals (detected_at DESC) WHERE expires_at > now();

-- Baselines (existing BaselineStore → PG)
CREATE TABLE metric_baselines (
  metric_key TEXT NOT NULL,
  date DATE NOT NULL,
  value DOUBLE PRECISION NOT NULL,
  PRIMARY KEY (metric_key, date)
);

-- Multi-tenant
CREATE TABLE tenants (
  id UUID PRIMARY KEY,
  name TEXT,
  plan TEXT,
  api_key_hash TEXT
);
```

**TTL:** Cron deletes `wallet_market_state` rows where `last_action_at < now() - 7d`. `risk_signals` expire via `expires_at`.

**Cost:** **~$25–50/mo** (Neon/Supabase Pro or RDS micro).

### 3.4 Redis

| Key pattern | Purpose | TTL |
|-------------|---------|-----|
| `mv:market:{id}:summary` | Precomputed market dashboard JSON | 60s |
| `mv:leaderboard:borrowers:{market}` | Top borrowers cached | 60s |
| `price:{chain}:{asset}:{block}` | Price cache | 7d |
| `reorg:buffer:{chain}` | Sorted set of pending head txs | 1h |
| `ratelimit:{api_key}` | Token bucket | 1m |

**Cost:** **~$15/mo** (Upstash or ElastiCache micro).

### 3.5 S3/R2 — L0 cold path

Reuse ParaLens `DataStore` Parquet schema v2:
- HyperSync chunks
- RPC trace/prestate responses

7d lifecycle rule on bucket. **~$5–10/mo** for Morpho-only volume.

---

## 4. Data model (complete)

### 4.1 Core entities

**`wallets`** (PG — dimension table)
```sql
CREATE TABLE wallets (
  address TEXT PRIMARY KEY,
  first_seen_at TIMESTAMPTZ,
  last_seen_at TIMESTAMPTZ,
  entity_label TEXT,          -- optional
  is_flagged BOOLEAN DEFAULT false,
  flagged_category TEXT,
  integrator_source TEXT,     -- first-touch integrator
  total_volume_usd_7d NUMERIC,
  cohort TEXT,
  archetype TEXT
);
```

**`wallet_behavior`** (CH — append-only features, 7d)
```sql
-- Derived features for ML/scoring
(wallet, as_of_date,
 borrow_count, repay_count, liquidated_count,
 avg_hold_hours, leverage_ratio_proxy,
 cross_market_count, batch_tx_ratio,
 failed_tx_ratio, pnl_usd_7d)
```

**`wallet_cohorts`** (PG — current assignment)
```sql
(wallet, cohort, confidence, assigned_at, expires_at)
```

**`liquidation_events`** (CH)
```sql
(tx_hash, block_time, market_id,
 liquidator, borrower, seized_usd, repaid_usd,
 in_batch BOOLEAN, succeeded BOOLEAN)
ORDER BY (market_id, block_time)
```

**`integrator_attribution`** (CH)
```sql
(integrator, day, new_wallets, returning_wallets,
 borrow_usd, supply_usd, sticky_7d_ratio)
```

### 4.2 Denormalization decisions

| Query pattern | Strategy |
|---------------|----------|
| Market dashboard | `market_snapshots_1m` MV in CH |
| Top borrowers per market | `wallet_market_state` in PG + Redis cache |
| Liquidation leaderboard | `liquidation_events` + hourly MV `liq_by_liquidator_1h` |
| Cohort flows | `cohort_transitions_1d` MV |
| Whale emergence | PG `wallet_market_state` + signal table |

**Rule:** dashboards read **only** rollups + Redis. Raw `classified_actions` for drill-down API only.

### 4.3 Aggregation ladder

```
classified_actions (row-level)
  → 1-minute market buckets (MV)
  → 1-hour wallet/market stats (scheduled job)
  → 1-day cohort + integrator stats (scheduled job)
  → baselines (PG, 30d rolling for z-scores)
```

---

## 5. Query layer

### 5.1 API architecture

```
Client → Cloudflare → API Gateway (rate limit)
      → Rust/Axum API (existing server pattern)
      → Redis (cache hit?)
      → ClickHouse (analytics) / Postgres (state)
```

**Endpoints (v1):**

| Endpoint | Source | Target latency |
|----------|--------|----------------|
| `GET /markets` | Redis → CH rollup | <50ms |
| `GET /markets/{id}/risk` | Redis → PG signals + CH | <80ms |
| `GET /markets/{id}/borrowers?top=25` | Redis → PG | <50ms |
| `GET /markets/{id}/liquidators` | Redis → CH MV | <50ms |
| `GET /wallets/{addr}/morpho` | PG + CH | <100ms |
| `GET /signals?severity=warn` | PG | <30ms |
| `GET /report/daily` | Precomputed JSON in S3 | <20ms |

GraphQL optional in v2 for curator custom dashboards.

### 5.2 Caching strategy

1. **Cache-aside:** API checks Redis `mv:*` keys
2. **Refresh:** background job writes Redis every 60s for top 50 markets
3. **Stale-while-revalidate:** serve 90s stale if CH slow
4. **CDN:** daily brief PDF/JSON on R2

### 5.3 Hitting <100ms

| Technique | Impact |
|-----------|--------|
| Precomputed 1m rollups | Eliminates full scans |
| Redis hot keys for top markets | 95% of traffic |
| CH projection indexes on `(market_id, bucket)` | 10× faster |
| No joins at request time | All joins in batch jobs |
| Pagination caps (`top=100` max) | Bounded work |

---

## 6. Analytics engine

### 6.1 Smart money score (0–100)

```
score = w1 * realized_pnl_percentile_7d
      + w2 * early_entry_bonus(market, before_util_spike)
      + w3 * reconcile_verified_bonus
      - w4 * leverage_farmer_penalty
      - w5 * flagged_penalty
```

**Buyer:** Curators. **Pain:** 8/10. **Defensibility:** needs trace PnL + reconciliation.

### 6.2 Borrower quality score

Per `(wallet, market)`:
- repayment consistency
- collateral diversity
- time-in-market
- historical near-liquidation events (health factor proxy from indexed positions)
- cross-protocol leverage flags

**Buyer:** Risk ops. **Pain:** 9/10.

### 6.3 Liquidation likelihood (predictive)

Features (7d rolling):
- utilization trend
- collateral asset volatility bucket
- borrower concentration
- oracle update frequency
- withdrawal velocity z-score
- historical failed liquidation rate in market

Model: logistic regression (MVP) → gradient boosting (v2). Output: `P(liquidation_event in next 24h per market)`.

**Buyer:** Risk ops. **Pain:** 10/10. **Alternatives:** none at actor level.

### 6.4 Whale emergence detection

Signal when:
- wallet's `borrow_usd` crosses 5% of market borrow (first time)
- OR 7d flow crosses $X with <3 prior txs
- AND cohort != `infrastructure`

Emit `risk_signal` **before** TVL dashboards update (actions precede indexers).

### 6.5 Cohort transitions

Track daily: `whale → exiting`, `retail → leverage_farmer`, `new → sticky` (return within 7d).

**Buyer:** Growth + Risk. **Pain:** 7/10.

### 6.6 Integrator stickiness

`sticky_7d_ratio = wallets_with_2plus_actions_7d / new_wallets_7d` per integrator.

**Buyer:** BD. **Pain:** 5/10 (nice-to-have, bundle with Risk).

---

## 7. Infrastructure

### 7.1 Recommended stack (lean production)

| Layer | Choice |
|-------|--------|
| Cloud | **Fly.io** or **Railway** (API) + **Hetzner** (workers/CH) |
| Containers | Docker, multi-stage Rust builds |
| Orchestration | Fly machines / k8s (k3s on Hetzner when >5 workers) |
| CI/CD | GitHub Actions → deploy on tag |
| Observability | Grafana Cloud free tier + Prometheus + Loki |
| Alerting | PagerDuty/Opsgenie for pipeline lag >30s |
| Backups | CH S3 backup daily; PG Neon PITR |
| DR | Secondary CH replica read-only; rebuild from S3 L0 in worst case |

### 7.2 Worker topology

```
3× classifier workers (8 vCPU each)
1× rollup worker
1× signal worker
1× API (2 instances HA)
```

---

## 8. Cost optimization (monthly estimate)

**Assumptions:** ~2M Morpho actions/week, 7d retention, 3 paying customers MVP.

| Item | Cost |
|------|------|
| HyperSync (Envio) | $0–200 (tier dependent) |
| RPC (QuickNode build) | $49–199 |
| Hetzner CH + workers (1 box) | $80–120 |
| Neon Postgres Pro | $25–50 |
| Redis Upstash | $10–20 |
| R2 storage | $5–15 |
| Fly API hosting | $20–40 |
| Grafana/monitoring | $0–50 |
| **Total MVP** | **~$200–650/mo** |

**Tradeoffs:**
- Managed ClickHouse Cloud: +$200/mo, −ops
- Self-hosted: −$150/mo, +0.5 eng day/mo
- Goldsky mirror: skip until enterprise

---

## 9. PMF evaluation by feature

| Feature | Buyer | Pain | Alternatives | Defensibility | Must-have? |
|---------|-------|------|--------------|---------------|------------|
| Per-market withdrawal concentration | Risk | 10 | None | High (actor attribution) | **Yes** |
| Liquidation forensics (batch-embedded) | Risk | 9 | Manual Dune | High (trace) | **Yes** |
| Failed liq cluster alerts | Risk | 9 | None | Medium | **Yes** |
| Whale exit before TVL move | Risk/Curators | 9 | Lagging subgraph | High | **Yes** |
| Borrower quality score | Risk | 8 | Internal spreadsheets | High | **Yes** |
| Curator vault rotation intel | Curators | 8 | Partial vault APIs | Medium | **Yes** (ACV) |
| Smart money leaderboard | Curators | 7 | Nansen (generic) | Medium | Nice-to-have |
| Integrator stickiness | BD | 5 | Internal GA | Low | Nice-to-have |
| Public DAO brief | DAO | 4 | DefiLlama | Low | Credibility |
| Usage/intent mix | Everyone | 3 | Subgraph | None | Table stakes |

---

## 10. Architecture recommendations

### 10.1 MVP (30 days, revenue-capable)

**Smallest architecture that sells:**

```
HyperSync poll (every block)
  → NATS JetStream
  → 2× Rust classifier workers (ParaLens)
  → ClickHouse (single node, 7d TTL)
  → Postgres (markets, signals, wallets)
  → Redis (top-market cache)
  → Axum API (5 endpoints)
  → Weekly brief cron → PDF/email
```

**Ship:**
1. Market risk dashboard (concentration, exit pressure, liq forensics)
2. Slack/webhook alerts for `risk_signals`
3. Daily brief (existing `render_brief`)
4. One design partner (Morpho risk or Gauntlet)

**Do NOT ship in MVP:** GraphQL, multi-chain, ML liquidation model, enterprise SSO.

**Revenue path:** $5–15k/mo retainer for "Morpho Risk Terminal" with 3 seats.

### 10.2 v2 (6 months)

- HyperSync websocket streaming
- Kafka if >10k tx/min
- Log-union indexer (full bundler capture)
- MetaMorpho vault expansion
- Logistic liquidation model
- Curator-specific workspaces
- API keys + Stripe billing
- Reconciliation worker for top-100 wallets/night

### 10.3 At 100× scale

- ClickHouse cluster (sharded by `market_id`)
- Separate ingest vs classify vs serve regions
- Iceberg on S3 for unlimited cold history
- Flink/RisingWave for streaming rollups
- Per-tenant CH row policies
- Dedicated RPC fleet
- **Still 7d hot** — cold tier on demand for enterprise

### 10.4 Overengineering today

| Component | Why skip |
|-----------|----------|
| Kafka | NATS JetStream sufficient |
| Iceberg / data lake | 7d retention |
| Elasticsearch | ClickHouse handles it |
| k8s | Fly + one Hetzner box |
| Real-time ML serving | Batch scores hourly |
| Multi-chain | Morpho Ethereum only |
| Custom Subsquid/Goldsky primary | Engine needs traces |

### 10.5 30-day revenue architecture (absolute minimum)

```
Cron: fetch_wallet --protocol morpho_blue --report (every 6h)
  → wallet_report.csv to R2
Cron: morpho --from-report --markets --baseline
  → protocol_intel.json + brief.md
Manual: deliver Slack alerts + Notion dashboard embed
Invoice: $10k pilot
```

Then replace CSV cron with streaming CH pipeline while customer is live. **The engine is done; the product is delivery + alerts + trust.**

---

## 11. Mapping to existing ParaLens code

| Production component | Existing artifact |
|---------------------|-------------------|
| Classifier worker | `analyze_transaction` + `classify_transaction` |
| Protocol rollups | `ProtocolIntelReport::build_v2` |
| Market attribution | `markets.rs`, `morpho::MorphoAction` |
| Cohorts | `cohort.rs` |
| Baselines/deviations | `baseline.rs` |
| Brief | `brief.rs` |
| L0 cache | `DataStore` Parquet v2 |
| Reconciliation | `reconcile` bin |
| Activity query | `protocol_activity_query` (wire into ingest) |

**First engineering sprint:** replace `fetch_wallet` cron with `protocol_activity_query` HyperSync stream → NATS → classifier → ClickHouse sink. Keep `morpho` bin logic as the rollup spec, port to CH materialized views.

---

## 12. Success metrics

| Metric | Target |
|--------|--------|
| Ingestion lag p99 | <5s |
| Dashboard p95 | <100ms |
| Classifier coverage | >99% Morpho txs |
| Bundler capture | >95% (post log-union) |
| Signal false positive rate | <10% (human eval) |
| Pilot → paid conversion | ≥1 in 30 days |

---

**Bottom line:** The moat is already in the Rust engine. Production is a **thin, fast serving layer** around classified Morpho actions: ClickHouse for speed, Postgres for signals/state, Redis for sub-100ms dashboards, NATS for reliable ingest. Ship Risk Terminal first — withdrawal concentration + liquidation forensics + whale exit alerts — at $10k/month before building the full Bloomberg.

# Audit 

I've now read the doc and audited the actual codebase behind it. Here's my honest, buyer-level read. I'll first anchor on what ParaLens really is, then get to the part you asked for: what has to be true for a buyer to be **100% sure** at release.

## What this project actually is (grounded, not the doc's promises)

The doc sells "Bloomberg for Morpho." The real asset underneath it is a **trace-level transaction intelligence engine** that's genuinely built:

- **L0→L6 pipeline is real and wired** end-to-end (`crates/core/src/analysis.rs`), 34 motif kinds, 39 intent kinds, ~56 grammar rules. This is the moat.
- **Morpho decode + market registry are production-grade** in `crates/core/src/morpho.rs` (Supply/Withdraw/Borrow/Repay/Collateral/Liquidate + `CreateMarket` market registry).
- **Protocol intelligence (`build_v2`)** in `crates/protocol` actually computes markets, withdrawal concentration, liquidation forensics (including batch-embedded + failed-liq via selector `0xd8eabcb8`), cohorts, usage, vaults, risk.
- **Wallet FIFO PnL + reconciliation** are real (`crates/wallet`), including `balanceOf` reconciliation in the `reconcile` bin.
- **Pricing is real** (Chainlink + DEX + registry derivation) — but mainnet-only and optional.

And here's the gap that matters for a buyer: **everything the doc calls the "production data platform" does not exist.** Zero references to ClickHouse, NATS, Kafka, or Redis anywhere in the code — they're in `.env.example` and this doc only. Today's actual delivery path is exactly section 10.5: `fetch_wallet` cron → `wallet_report.csv` → `morpho --from-report` → `protocol_intel.json` → a server that reads that static JSON from disk on every request.

So the honest framing: **the intelligence is real; the product is a batch CLI + a thin static-file API.** That's fine — but a buyer doesn't buy the engine. A buyer buys *trust in the numbers on the screen*. So let me reframe your question.

## "100% sure" is a trust problem, not a features problem

Your buyers (Morpho risk, Gauntlet, MetaMorpho curators) are people who have been **burned by wrong Dune dashboards**. They don't get sure because you have more tabs. They get sure when they cannot break your numbers. Confidence dies at the first number they can disprove. So the release bar is: *a skeptical risk analyst spends 30 minutes trying to catch you being wrong, and fails.*

Against that bar, here are the specific things in your own code that will lose the sale — ranked by how fast they'd get caught.

### 1. The capture gap — this is the sale-killer

The doc's headline differentiator (section 1.1) is **log-union capture**: catch Morpho activity even when routed through a bundler/aggregator (`tx.to` = router, logs from Blue). `protocol_activity_query` for exactly this **exists** (`crates/core/src/wallet_query.rs:97`) — but the CLI doesn't use it. `fetch_wallet --protocol morpho_blue` resolves to the singleton address and then runs `wallet_index_query` (tx.to only) at `apps/cli/src/bin/fetch_wallet.rs:428`.

A curator's first test is: "show me the liquidation on my vault's market from last Tuesday." If it went through a bundler and you miss it, you are done — permanently. **You cannot ship the Risk Terminal on `wallet_index_query`.** Wiring `protocol_activity_query` is the single highest-confidence-per-hour fix in the repo.

### 2. "Reconciliation-verified" is the trust story — and it's stubbed in the product path

Your actual, unfakeable moat over Nansen/Dune is: *"every number is reconciled against on-chain `balanceOf`."* The engine can do it (`reconcile` bin, `crates/wallet` reconciliation harness). But the delivered report never runs it: `reconciled_wallets` is a stub (`crates/protocol/src/report.rs:52` — "Phase C wires this") and every user comes out `"unverified"` (`crates/protocol/src/enrich.rs:166`).

So the pitch says "trace-verified, reconciled" and the artifact shows "unverified" on everyone. That's the exact contradiction a sharp buyer notices. For 100% sure, at least the **top-N wallets in every delivered report must carry a green "reconciled ✓" verdict with the balance delta shown.** That one column does more for trust than the entire ClickHouse section of the doc.

### 3. Verifiability / drill-down — the "click any number" test

Buyers get sure when they can click a dollar figure and land on the tx hash + the on-chain evidence. You have the raw material (per-leg `classified_actions`, tx hashes in the CSV, trace). What's missing is the **explicit "here's the proof" path in the deliverable**: number → tx hash → decoded Morpho action → (ideally) Etherscan link + reconciliation delta. Without drill-down, every number is "trust me," and no risk team pays for "trust me."

### 4. Freshness contradicts the flagship feature

The #1 sold signal is **"whale exit before TVL dashboards update"** (pain 9). Current delivery is a 6-hour cron producing a static file. A subgraph updates faster than that. You literally cannot deliver "before the subgraph" on a 6h batch. Either (a) reposition the flagship as *forensic* ("we explain the exit the subgraph can't"), or (b) get head ingestion to minutes before you make the latency claim. Don't sell a latency promise the pipeline can't keep — that's a trust bomb with a timer.

### 5. The corpus is your accuracy proof — and it's thin where you're selling

The corpus (`crates/core/tests/corpus/`) is the *only* artifact that proves classification correctness, and it's your best sales collateral ("here are N real liquidations, classified correctly, in CI, offline"). Today: **9 fixtures, lending-heavy, and zero standalone-liquidation and zero failed-liquidation-cluster fixtures** — despite those being "must-have" features (doc section 9, pain 9). Per your own CLAUDE.md rule, every sold classification needs a fixture. Before release, the corpus should contain real examples of *every signal you charge for*, especially: a bundler-routed liquidation, a failed-liq cluster, and a `SupplyCollateral`/`WithdrawCollateral` case (these decode but have no fixture).

### 6. Dollar correctness + labels

Every number a buyer sees is USD. Pricing is real but the `morpho` bin passes `symbol_of = |_| None` (`apps/cli/src/bin/morpho.rs:133`) and market labels only resolve if `market_registry.json` is present. A report full of `0xBBBB…` addresses and unpriced legs reads as "beta." For 100% sure: resolved token symbols, human market labels ("wstETH/USDC · 86%"), and an explicit, visible **data-quality line** ("N legs unpriced, M% coverage") on every artifact. Stating your own coverage honestly *increases* trust; hiding it destroys it.

### 7. Signal false-positive rate — no alerting exists yet

Your own success metric is <10% FP (human eval). There is currently **no alert delivery** at all (deviations are computed in `baseline.rs`, nothing sends them). Risk teams churn on alert fatigue faster than anything. Don't ship alerts until you've measured FP on real history. One noisy week and the pilot is dead.

## The release-readiness checklist a buyer implicitly runs

For a buyer to be 100% sure, these must all be true — this is the bar, in priority order:

1. **Completeness**: "Show me a bundler-routed liquidation." → caught (needs `protocol_activity_query` wired).
2. **Verifiability**: "Prove this $2.3M number." → click → tx hash → decoded action → on-chain proof.
3. **Reconciliation**: top wallets show a real reconciled ✓ + balance delta, not "unverified."
4. **Accuracy proof**: a public/shareable corpus of real Morpho events (incl. liquidations, failed-liqs) classified correctly, offline, in CI.
5. **Honest data quality**: every artifact states pricing coverage, window bounds, and FIFO/heuristic caveats up front.
6. **Freshness matches the claim**: either reposition the "before TVL" claim as forensic, or hit minutes-level head ingest.
7. **Signal trust**: measured FP rate before any alert fires.

## My recommendation on framing the release

Don't release "Bloomberg for Morpho." Release **"the Morpho Liquidation & Exit Forensics that reconcile to the chain"** — narrow, provable, and aimed at pain 9–10 buyers (risk ops). The buyer gets sure because the scope is small enough that you can be *demonstrably, checkably correct* on all of it. The doc's own section 10.5 already knows this; the trust gaps above are what stand between that CSV cron and a check.

The good news: none of the seven gaps require the ClickHouse/NATS/Kafka platform. They're all **wiring existing engine capability into the delivered artifact + proving it in the corpus.** That's weeks, not quarters.

---

Want me to turn this into a concrete, ordered engineering punch-list (a "release trust gate" doc), or just start on #1 — wiring `protocol_activity_query` into `fetch_wallet` so bundler-routed Morpho traffic is actually captured (with a corpus fixture to pin it)? I'd start with #1 since it's the fastest path from "beta" to "a buyer can't catch us missing anything."
