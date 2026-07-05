You're right that ~5,000 ms per transaction is too slow for an API — but the fix is **not** making `analyze_transaction` run in sub-milliseconds. Those are two different problems.

## What's actually slow

HyperSync is doing its job. Wallet **discovery** (finding tx hashes) is fast. The bottleneck is **per-transaction classification**, which runs the full L0→L6 engine plus several RPC calls that HyperSync cannot replace.

Rough cost breakdown for one classified tx in `fetch_wallet`:

| Stage | What happens | Typical cost |
|-------|----------------|--------------|
| **L0 data** | tx + trace + logs + block | ~0 ms if HyperSync prefetch cache hit; **500 ms–2 s** if cold RPC |
| **Prestate** | `prestateTracer` via QuickNode (every tx) | **1–3 s** per call |
| **L1–L5** | TVFG, motifs, intent (pure CPU) | **~40–100 ms** (corpus: 9 txs in 0.37 s, zero RPC) |
| **L6 pricing** | Chainlink + `eth_call` per asset/pool | **500 ms–2 s** (many RPCs per tx) |

So ~5 s is expected when prestate + pricing + cold I/O all run sequentially. HyperSync removed the old 4–5 Geth round-trips per tx; what's left is archive RPC and CPU work.

The classification loop is also **fully sequential** — no parallelism:

```574:600:apps/cli/src/bin/fetch_wallet.rs
    for (index, tx) in to_classify.iter().enumerate() {
        // ...
        let started = Instant::now();
        let outcome = classify_transaction(
            provider, registry, rpc_url, tx_hash, chain_id, ctx, on_stage,
        )
        .await;
        let elapsed_ms = started.elapsed().as_millis();
```

And every tx still hits prestate RPC (rate-limited to 15/s):

```99:110:apps/cli/src/bin/fetch_wallet.rs
async fn fetch_balance_diff<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Option<paralens::l1_evidence::BalanceDiff> {
    prestate_limiter().acquire().await;
    match provider.fetch_prestate_diff(tx_hash).await {
```

The HTTP server path is worse: it uses QuickNode for **everything** on every request, with no `DataStore` cache:

```254:260:apps/server/src/bin/server.rs
    // Stateless QuickNode provider (no DataStore): every request hits QuickNode.
    let provider = ChainnodesProvider::new(state.quicknode_url.as_str(), chain_id)
    // ...
    let balance_diff = provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None);
```

## Sub-millisecond API: wrong layer

You **cannot** get sub-ms API by speeding up `analyze_transaction`. That function is a **batch worker**, not a request handler.

Your own architecture doc already states the split:

```47:47:docs/morpho/1_e2e_arch.md
**Design principle:** separate the *truth path* (immutable classified events) from the *serving path* (pre-aggregated rollups). Dashboards never scan raw traces.
```

```mermaid
flowchart LR
  subgraph ingest["Ingest (seconds per tx — OK)"]
    HS[HyperSync index]
    CL[Rust classifier workers]
    PG[(Postgres)]
    CH[(ClickHouse)]
  end
  subgraph serve["Serve (sub-100ms target)"]
    R[(Redis hot cache)]
    API[API]
  end
  HS --> CL --> PG
  CL --> CH
  PG --> R
  CH --> R
  R --> API
```

| Goal | Target | How |
|------|--------|-----|
| Bulk indexing | seconds/tx acceptable | Async workers, cache L0, defer prestate |
| Dashboard API | **<100 ms** (your doc) | Precomputed rollups in Redis/CH/PG |
| True sub-ms | hot cache only | Redis `GET` on materialized keys |

Sub-ms is realistic only for **cache hits** on precomputed data (e.g. `GET /markets/{id}/risk` → Redis key written by a background job). Not for `POST /analyze` on a live tx hash.

## HyperIndex vs what you have

You're already using **HyperSync directly** via the Rust client — the same engine that powers [HyperIndex](https://docs.envio.dev/). HyperIndex adds event handlers + GraphQL + a DB; it does **not** replace trace reconstruction, L0–L6 classification, or `prestateTracer`.

| Tool | Good for | Does NOT do |
|------|----------|-------------|
| **HyperSync** (current) | Bulk tx/trace/log fetch, wallet index | Classification, pricing, prestate |
| **HyperIndex** | Morpho log-union indexing, GraphQL over events | Trace-verified intent, actor attribution, PnL |
| **ParaLens engine** | L0–L6 classification, Morpho actions | Fast serving (needs storage layer) |

HyperIndex is worth adding for **protocol-scoped event discovery** (Morpho `Supply`/`Borrow`/etc.), but you'd still run Rust classifier workers on discovered tx hashes. It doesn't eliminate the 5 s problem by itself.

## What to do (prioritized)

### A. Speed up bulk indexing (get 5 s → ~100–300 ms/tx)

1. **Confirm HyperSync prefetch cache hits** — `fetch_wallet` already prefetches enrichment; verify you're not falling back to per-tx live queries (watch for `"enrichment prefetch failed"` in logs).

2. **Defer or skip prestate in bulk** — it's a guardrail for ~15% of txs (FOT/rebasing), not a classification input. Run prestate in a second pass only when L6 flags `BalanceDiffRequired`.

3. **Decouple pricing from classification** — classify first (`price_rpc_url: None`), price in a batch job with block-level cache (`price:{chain}:{asset}:{block}` per your arch doc §2.4). One Chainlink read per block, not per tx.

4. **Parallelize workers** — classification is CPU-bound L1–L5; run N concurrent classifiers (e.g. `buffer_unordered(32)`) once L0 is cached in memory.

5. **Persist classified rows** — write `WalletClassifyRowV4` / `classified_actions` to Postgres keyed by `(chain_id, tx_hash, classifier_version)`. Never re-classify on read.

### B. Build the sub-ms (really sub-100ms) API

1. **Stop serving `POST /analyze` for dashboards** — keep it as a debug/diagnostic endpoint only.

2. **Materialize rollups** — minute/hour market buckets, wallet Morpho state, signals (your doc §2.1 stages H–I).

3. **Redis hot keys** for top markets/wallets; API does cache-aside, no joins at request time.

4. **Idempotent ingest pipeline** — Kafka/NATS `TxDiscovered` → classifier workers → `classified_actions` table (your doc §1.3–1.4).

## Bottom line

- **5 s/tx is an I/O + sequential pipeline problem**, not a HyperSync problem. The Rust engine itself is ~50 ms when data is local (corpus proves this).
- **Sub-ms API = read precomputed data from Redis**, not classify on demand.
- **HyperIndex** complements HyperSync for event indexing but doesn't replace the ParaLens classifier — that's your moat.

If you want, I can next: (1) add stage-level timing to `fetch_wallet --verbose` so you see exact L0/prestate/L6 splits on a real wallet run, or (2) sketch the minimal Postgres + Redis serving layer for one endpoint like `GET /wallets/{addr}/morpho`.