# Paralens: Full Canonical Behavior Guide (A–Z)

## Understanding to Scaling

> Paralens converts raw blockchain activity into deterministic, explainable behavioral facts and rule-based risk signals for any on-chain entity — without judging intent, legality, or morality.

---

## Table of Contents

1. [A. Architecture Overview](#a-architecture-overview)
2. [B. Data Model & DAG](#b-data-model--dag)
3. [C. Canonical Behavior Classes (CBCs)](#c-canonical-behavior-classes-cbcs)
4. [D. Detection Heuristics](#d-detection-heuristics)
5. [E. Behavioral Dimensions](#e-behavioral-dimensions)
6. [F. Rule System](#f-rule-system)
7. [G. Implementation Map](#g-implementation-map)
8. [H. Data Flow & Pipelines](#h-data-flow--pipelines)
9. [I. Scaling Guide](#i-scaling-guide)

---

## A. Architecture Overview

### Core Principle

All intelligence is derived from:

```
(entity, actions, time windows)
```

- **Entity**: EOA (wallet), smart contract, or transaction
- **Actions**: Normalized value-relevant events (transfers, swaps, calls)
- **Time window**: Block range or timestamp window

**No off-chain data is required.** Everything is on-chain, deterministic, and replayable.

### System Layers

```
┌─────────────────────────────────────────────────────────────────┐
│                    Raw Blockchain Data                           │
│  (Transactions, Logs, Traces via HyperSync)                      │
└────────────────────────────┬────────────────────────────────────┘
                             │
                             ▼
┌─────────────────────────────────────────────────────────────────┐
│                    Asset Flow DAG                                │
│  (Nodes = actors, Edges = asset movements)                       │
└────────────────────────────┬────────────────────────────────────┘
                             │
                             ▼
┌─────────────────────────────────────────────────────────────────┐
│                    Canonical Behavior Detection                  │
│  (Heuristics, metrics, rule evaluation)                         │
└────────────────────────────┬────────────────────────────────────┘
                             │
                             ▼
┌─────────────────────────────────────────────────────────────────┐
│                    Behavioral Dimensions & Rules                 │
│  (6 dimensions, rule families, risk aggregation)                │
└─────────────────────────────────────────────────────────────────┘
```

---

## B. Data Model & DAG

### Node

A participant in the flow graph.

| Type | Representation | Example |
|------|----------------|---------|
| Wallet / EOA | 20-byte address | `0xD1a923…` |
| Smart contract | 20-byte address | Pool, router, vault |
| Mint/Burn | `0x0` (null address) | Token creation/destruction |

**API**: `Node::addr_short()` — display format `0x1234…5678`

### Asset

Kind of value moving along an edge.

| Variant | Description | Identification |
|---------|-------------|----------------|
| `ETH` | Native token | — |
| `ERC20` | Fungible token | Contract address (20 bytes) |
| `ERC721` | Non-fungible | Contract + tokenId (32 bytes) |
| `ERC1155` | Multi-token | Contract + tokenId (32 bytes) |

### Edge

One directed asset flow.

```
from → to : asset @ amount (provenance)
```

| Field | Type | Description |
|-------|------|--------------|
| `from` | Node | Sender |
| `to` | Node | Receiver |
| `asset` | Asset | ETH, ERC20, ERC721, ERC1155 |
| `amount` | u128 | Wei (ETH) or token units |
| `provenance` | String | Source: "Transaction.value", "Trace [0,1]", "Log 5" |

### DAG (Directed Acyclic Graph)

- **Vertices**: All unique `from` and `to` across edges
- **Edges**: Asset flows with provenance
- **Build sources**:
  1. `Transaction.value` — top-level ETH
  2. Trace `value` — internal ETH transfers
  3. Logs — `Transfer`, `TransferSingle` events

### Standard Event Signatures

| Event | Topic0 (keccak256) | Usage |
|-------|--------------------|-------|
| ERC20/721 Transfer | `0xddf252ad1be2c89b…` | From, to, value/tokenId |
| ERC1155 TransferSingle | `0xc3cda5200e8c4100…` | Operator, from, to, id, value |

---

## C. Canonical Behavior Classes (CBCs)

Canonical behaviors are **protocol-agnostic patterns** detectable from the DAG structure alone. They describe *what* happened, not *which* protocol.

### C.1 Flash Loan

**Definition**: Borrow and repay the same asset in one atomic transaction; net flow per asset ≈ 0.

**Graph signature**: For a node, same-asset inflows ≈ outflows (within tolerance).

**Heuristic**: `is_flash_loan_heuristic(dag, subject)` — net flow per asset = 0 for all assets.

**Typical actors**: Arbitrageurs, liquidators, MEV bots.

---

### C.2 Multi-Asset Swap

**Definition**: One entity receives asset A and sends asset B (or vice versa) in the same tx.

**Graph signature**: Node has incoming edge(s) in asset(s) X and outgoing edge(s) in asset(s) Y, X ≠ Y.

**Detection**: Group edges by subject; check `Asset` variety in inflows vs outflows.

---

### C.3 NFT Mint

**Definition**: Token creation — `from` = 0x0 for ERC721/ERC1155.

**Graph signature**: Edge with `from == Node([0u8; 20])` and asset = ERC721 or ERC1155.

**Detection**: Filter edges where `from` is null address and asset is NFT type.

---

### C.4 NFT Burn

**Definition**: Token destruction — `to` = 0x0 for ERC721/ERC1155.

**Graph signature**: Edge with `to == Node([0u8; 20])` and asset = ERC721 or ERC1155.

---

### C.5 Lending / Borrowing

**Definition**: Collateral in, borrowed asset out; later reverse.

**Graph signature**: 
- **Deposit**: Node sends asset A to contract, receives receipt/shares
- **Borrow**: Node receives asset B from contract
- **Repay**: Node sends asset B back

**Note**: Single-tx detection often conflates with flash loan; temporal analysis across blocks disambiguates.

---

### C.6 Arbitrage

**Definition**: Buy low in venue A, sell high in venue B; profit extracted in a third asset.

**Graph signature**: 
- Multi-hop: A → B → C (different assets)
- Net positive in one asset (profit)
- Involves multiple DEX-like interactions

**Detection**: Combine multi-asset swap + net flow analysis across hops.

---

### C.7 MEV (Maximal Extractable Value)

**Definition**: Value extracted by reordering, inserting, or sandwiching transactions.

**Graph signature**:
- Flash loan often present
- Sandwich: victim tx between two attacker txs
- Net flow to extractor (MEV bot)

**Detection**: Often a composite of flash loan + arbitrage + timing analysis.

---

### C.8 Bridge / Cross-Chain

**Definition**: Lock on chain A, mint/release on chain B.

**Graph signature** (single chain view):
- Lock: send to bridge contract, `to` = bridge
- Mint: `from` = 0x0 or bridge, wrapped asset

**Detection**: Bridge contract as hub; lock + mint patterns.

---

### C.9 Passthrough / Relay

**Definition**: Value received and forwarded with minimal holding.

**Graph signature**: 
- High `passthrough_ratio`: out ≈ in
- Low `receive_to_send_latency`

**Detection**: Flow metrics (Dimension 2).

---

### C.10 Liquidity Add / Remove

**Definition**: Add two+ assets to pool, receive LP tokens; or burn LP, receive two+ assets.

**Graph signature**:
- **Add**: Two+ outgoing edges (different assets) to pool; one incoming (LP token)
- **Remove**: One outgoing (LP); two+ incoming (assets)

---

### C.11 Summary Table

| CBC | Primary DAG Signal | Extends To |
|-----|--------------------|------------|
| Flash Loan | Net flow ≈ 0 per asset | Arbitrage, MEV |
| Multi-Asset Swap | In/out different assets | DEX swap |
| NFT Mint | from = 0x0, NFT | — |
| NFT Burn | to = 0x0, NFT | — |
| Lending | Collateral + borrowed asset flows | Flash loan (single-tx) |
| Arbitrage | Multi-hop, profit asset | MEV |
| MEV | Flash loan + sandwich/arb | — |
| Bridge | Lock/mint via bridge hub | — |
| Passthrough | in ≈ out, low latency | Mixer, relay |
| LP Add/Remove | Multi-asset ↔ LP token | — |

---

## D. Detection Heuristics

### Implemented

#### D.1 Flash Loan Heuristic

```rust
pub fn is_flash_loan_heuristic(dag: &DAG, subject: Node) -> bool
```

- Projects DAG to subject-only edges
- Computes net flow per asset: `+inflow - outflow`
- Returns `true` iff all net flows are 0

**Limitation**: Strict equality; real flash loans may have dust. Consider a tolerance (e.g. 1%).

### To Implement

| Heuristic | Logic | Complexity |
|-----------|-------|------------|
| `is_multi_asset_swap` | Different assets in vs out | O(edges) |
| `is_nft_mint` | `from == 0x0` + ERC721/1155 | O(edges) |
| `is_nft_burn` | `to == 0x0` + ERC721/1155 | O(edges) |
| `is_passthrough` | passthrough_ratio ≥ threshold | Needs timestamps |
| `is_arbitrage` | Multi-hop + net profit | O(edges²) |

---

## E. Behavioral Dimensions

Six orthogonal dimensions answer different questions about an entity.

### E.1 Activity & Temporal

**Question**: How does this entity operate over time?

| Metric | Description |
|--------|-------------|
| `tx_count(window)` | Number of actions |
| `inter_tx_mean` | Avg time between actions |
| `inter_tx_std` | Variance of timing |
| `burst_ratio` | % of actions in short bursts |
| `activity_entropy` | Predictability of timing |
| `active_hours_ratio` | Fraction of hours with activity |

**Use**: Bots vs humans; burst detection.

---

### E.2 Flow & Value Movement

**Question**: Does value accumulate, pass through, or cycle?

| Metric | Description |
|--------|-------------|
| `total_in` | Value received |
| `total_out` | Value sent |
| `net_flow` | In − Out |
| `flow_symmetry` | min(in,out) / max(in,out) |
| `receive_to_send_latency` | Time between in → out |
| `passthrough_ratio` | % value forwarded |

**Use**: Routers, mixers, wash patterns.

---

### E.3 Counterparty Structure

**Question**: Who does this entity interact with?

| Metric | Description |
|--------|-------------|
| `unique_counterparties` | Distinct addresses |
| `top_counterparty_share` | % volume to top counterparty |
| `counterparty_entropy` | Distribution spread |
| `repeat_interaction_rate` | Reuse frequency |
| `loop_detection` | Cycles detected |

**Use**: Hub-and-spoke, star, circular structures.

---

### E.4 Asset Behavior

**Question**: What assets does this entity touch?

| Metric | Description |
|--------|-------------|
| `unique_assets` | Number of assets |
| `dominant_asset_ratio` | Share of top asset |
| `asset_turnover_rate` | Speed of asset changes |
| `native_vs_token_ratio` | ETH vs ERC20 |

**Use**: Bots, bridges, traders, treasuries.

---

### E.5 Contract & Protocol Interaction

**Question**: Is this entity protocol-centric?

| Metric | Description |
|--------|-------------|
| `unique_contracts` | Contracts touched |
| `router_interaction_ratio` | DEX router usage |
| `bridge_interaction_ratio` | Bridge usage |
| `protocol_concentration` | Dependency on one protocol |

**Use**: DEX traders, LP bots, bridges.

---

### E.6 Execution Semantics

**Question**: How are transactions executed?

| Metric | Description |
|--------|-------------|
| `gas_used_mean` | Avg gas |
| `gas_variance` | Optimization patterns |
| `internal_call_depth` | Call stack depth |
| `revert_rate` | Failed execution ratio |
| `proxy_usage` | Delegatecall patterns |

**Use**: Automation vs human; orchestration.

---

## F. Rule System

### Rule Definition

```
Rule(entity_metrics, window, thresholds) → signal
```

**Properties**: Stateless, windowed, versioned, replayable, explainable, threshold-based.

### Rule Families

| Family | Examples |
|--------|----------|
| **Velocity** | HIGH_TX_FREQUENCY, BURST_ACTIVITY, CLOCKED_EXECUTION |
| **Flow Structure** | PASSTHROUGH_WALLET, FLOW_SYMMETRY, RAPID_RECEIVE_SEND |
| **Counterparty** | HUB_AND_SPOKE, COUNTERPARTY_LOOP, HIGH_CONCENTRATION |
| **Asset** | ASSET_EXPLOSION, SINGLE_ASSET_DEPENDENCY, RAPID_ASSET_ROTATION |
| **Protocol** | DEX_ROUTER_LIKE, BRIDGE_HEAVY_USAGE, SINGLE_PROTOCOL_OPERATOR |
| **Change Detection** | DORMANT_TO_ACTIVE, SUDDEN_VOLUME_SPIKE, BEHAVIORAL_REGIME_CHANGE |

### Example Rule: RAPID_PASSTHROUGH_V1

**Definition**: Entity forwards ≥80% of received value within 5 minutes.

**Thresholds**:
- `passthrough_ratio ≥ 0.8`
- `latency ≤ 300s`

**Output**:
```json
{
  "rule_id": "RAPID_PASSTHROUGH_V1",
  "score": 0.85,
  "evidence": ["tx1", "tx2"]
}
```

### Risk Aggregation

```
risk_score = Σ(rule_score × rule_weight) / Σ(weights)
```

Labels: Low, Medium, Suspicious, High-Risk. Every component is traceable.

---

## G. Implementation Map

### Module Overview

| Module | Purpose |
|--------|---------|
| `dag` | DAG construction, nodes/edges, flash loan heuristic |
| `dag_ts` | Timestamped DAG, balance deltas, temporal flow |
| `wallet_query` | HyperSync queries (wallet, tx-by-hash, traces) |
| `run` | Runners: `test_function`, `check_by_wallet`, `check_by_txn`, `cp` |
| `format` | `pretty_json` for output |
| `struct` | BlockField, TransactionField, LogField, TraceField enums |

### Key Functions

| Function | Module | Description |
|----------|--------|-------------|
| `build_dag` | dag | Build DAG from tx, logs, traces |
| `tx_to_edge` | dag | Transaction.value → Edge |
| `trace_to_edges` | dag | Trace value → Edges |
| `log_to_edges` | dag | Transfer logs → Edges |
| `project_subject` | dag | Subgraph for one node |
| `is_flash_loan_heuristic` | dag | Flash loan detection |
| `compute_delta` | dag_ts | Balance history from timestamped edges |
| `wallet_enrichment_query` | wallet_query | Wallet tx query |
| `transaction_by_hash_query` | wallet_query | Single tx query |

### HyperSync Integration

- **Main endpoint**: `https://eth-traces.hypersync.xyz`
- **Auth**: `ENVIO_API_TOKEN`
- **Join mode**: `JoinAll` (tx + logs + traces together)

---

## H. Data Flow & Pipelines

### Single Transaction Flow

```
tx_hash → HyperSync query → tx, logs, traces
         → group_logs_by_tx, group_traces_by_tx
         → build_dag(tx, logs, traces)
         → For each node: is_flash_loan_heuristic(dag, node)
         → (future) Other CBC heuristics, rule evaluation
```

### Wallet Enrichment Flow

```
wallet + from_block → wallet_enrichment_query
                    → Stream/batch HyperSync response
                    → Group by tx hash
                    → For each tx: build_dag → CBC detection
                    → Aggregate per-wallet metrics
```

### Timestamped DAG (dag_ts)

```
Edges (from, to, asset, amount, timestamp)
    → sort by timestamp
    → compute_delta: balance history per node
    → Enables: receive_to_send_latency, passthrough_ratio
```

---

## I. Scaling Guide

### I.1 Single Machine

**Current**: One tx or wallet batch at a time.

**Improvements**:
- **Parallel tx processing**: ` rayon::par_iter()` over transactions
- **Batch block ranges**: Process blocks in chunks (e.g. 10k blocks)
- **In-memory indexing**: Cache DAGs by tx hash for reuse

---

### I.2 Streaming & Batching

**HyperSync**: Supports streaming; paginate by block range.

**Strategy**:
1. Split block range into chunks (e.g. 1k–10k blocks)
2. Query chunks concurrently (respect rate limits)
3. Merge logs/traces by tx client-side
4. Process txs in parallel within each chunk

---

### I.3 Storage & Persistence

| Layer | Options |
|-------|---------|
| Raw data | Parquet, Arrow (HyperSync-native) |
| DAGs | Serialize `DAG` to JSON/binary per tx |
| Metrics | Time-series DB (TimescaleDB, QuestDB) |
| Rules | Versioned config (YAML/JSON) |

---

### I.4 Distributed Scaling

**Sharding**:
- By block range
- By entity address (hash mod N)
- By time window

**Workers**:
- One worker per shard
- Coordinator aggregates results
- Use message queue (Redis, Kafka) for task distribution

---

### I.5 Performance Targets

| Scale | Target | Approach |
|-------|--------|----------|
| 1 tx | <100ms | Direct build_dag + heuristics |
| 1k txs | <10s | Parallel + batched HyperSync |
| 1M txs | Hours | Sharded workers + persistent storage |
| Real-time | Sub-block | Stream + incremental DAG updates |

---

### I.6 Checklist for Production

- [ ] Rate limiting for HyperSync API
- [ ] Retry with backoff for network errors
- [ ] Metrics (prometheus): tx_rate, latency, error_count
- [ ] Graceful shutdown for streaming workers
- [ ] Deterministic replay: fixed block range, versioned rules
- [ ] Audit trail: store rule inputs/outputs for disputes

---

## Appendix: Quick Reference

### Building a DAG

```rust
let dag = build_dag(&tx, logs, traces);
for node in dag.nodes() {
    if is_flash_loan_heuristic(&dag, node) {
        // Flash loan detected
    }
}
```

### Projecting to a Subject

```rust
let sub = dag.project_subject(subject);
// sub.edges: only flows where subject is sender or receiver
```

### Balance History (dag_ts)

```rust
let edges = example_dag(); // or from real data
let history = compute_delta(&edges);
// history: HashMap<Node, Vec<BalanceStep>>
```

---

*Document version: 1.0 | Paralens | Last updated: 2025-02*
