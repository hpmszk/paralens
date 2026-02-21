# Paralens: Project Overview

## What the project can do right now

### Data ingestion & queries
- **HyperSync integration:** Fetch blocks, transactions, logs, and traces from Envio HyperSync (Ethereum). Requires `ENVIO_API_TOKEN`; optional `HYPERSYNC_URL` (e.g. `https://eth-traces.hypersync.xyz` for trace-heavy use).
- **Query builders:**  
  - `transaction_by_hash_query(tx_hash)` — single-tx lookup with block, logs, traces (status, gas used, etc.).  
  - `wallet_enrichment_query(addresses, from_block)` — all txs where `from` or `to` is in the set.  
  - `traces_for_block_range_query(from, to_excl)` — traces-only for a block range.
- **Ingest:** `bundle_from_response(response, tx_hash)` extracts one tx + its block/logs/traces; `raw_transaction_from_bundle(bundle)` converts to the engine’s `RawTransaction` (L0 boundary).

### Value-flow engine (L0 → L4)
- **L0 (Boundary):** `RawTransaction` from HyperSync: hash, from, to, value, gas_used, status, logs, traces. Logs/traces are sorted (by index / depth-first). Failed txs are not dropped; they are classified and gas is still available.
- **L1 (Reconstruction):** `reconstruct_movements(raw)` turns raw data into a list of **movements** (from, to, asset, amount, origin).  
  - **Success only:** Reverted txs (`status != 1`) produce **no** movements (institutional semantics).  
  - **Assets:** Native ETH (tx value + call traces, including selfdestruct), ERC20 (Transfer logs), ERC721 (Transfer logs with tokenId).  
  - Traces with `error` set are skipped; delegatecall/staticcall do not create ETH movements.
- **L2 (Transfers):** `movements_to_transfers(movements, tx_hash)` — same data with stable **transfer_id** (derived from tx hash + execution index). Used everywhere downstream.
- **L3 (Flow):** `compute_flow_state(transfers)` — per (address, asset): gross_in, gross_out, net; plus deterministic **flow_hash** and conservation warnings (e.g. ERC20 mint/burn imbalance).
- **L4 (Primitives):** `detect_all(flow, transfers)` — partitions transfers into **atomic economic primitives**: Mint, Burn, Exchange, SingleAssetInflow/Outflow, MultiAssetInflow/Outflow, RoundTripSameAsset, Unclassified. Deterministic, no protocol-specific names; each transfer belongs to at most one primitive.

### Execution outcome (no ignoring failed txs)
- Every run returns an **ExecutionOutcome**: `Success { gas_used }` or `Reverted { gas_used }`.  
- Reverted txs: no movements/transfers/flow, but status and gas_used are always available for analytics (e.g. “Status: Reverted”, “Gas used: X”).

### Public API (library)
- **Run pipeline:** `run(raw)` → `(ExecutionOutcome, movements, transfers, flow)`; `run_with_primitives(raw)` adds `Vec<Primitive>`.
- **Exports:** ExecutionOutcome, RawTransaction, Movement, Transfer, FlowState, FlowEntry, AssetId, Primitive, PrimitiveKind, TransferRef, TransferGraph, TransferEdge, EngineConfig, boundary/query/ingest helpers.

### Binaries
- **wallet_query:** `cargo run --bin wallet_query <tx_hash>`. Fetches the tx via HyperSync, runs L0→L4, prints Status/Gas used, Transfers (L2), Flow state (L3) table, and Primitives (L4).

### Tests
- **Engine tests:** Conservation (native ETH, ERC20), determinism, WETH wrap/unwrap, multi-hop swap, selfdestruct, flash loan, fee-on-transfer, NFT, reentrancy, failed trace vs failed tx, zero-value, refunds, builder payments, proptest for random ERC20 and flow_hash stability.
- **Primitive tests:** Mint, Burn, Exchange, RoundTripSameAsset detection.
- **Transfer graph test:** Connected components (union-find).
- **Integration tests:** `tests/determinism_permutation.rs`, `tests/trace_address_ordering.rs`, `tests/high_cardinality.rs` (using `tests/common` helpers).

---

## Architecture (layers)

```
  HyperSync response
         │
         ▼
  ┌─────────────────────────────────────────────────────────────────┐
  │  Ingest: bundle_from_response → HypersyncTxBundle                 │
  │  Boundary: raw_transaction_from_bundle → RawTransaction (L0)    │
  └─────────────────────────────────────────────────────────────────┘
         │
         ▼
  ┌─────────────────────────────────────────────────────────────────┐
  │  L1 Reconstruction   RawTransaction → Vec<Movement>                │
  │  (reverted tx → []; success → tx value + traces + ERC20/721 logs) │
  └─────────────────────────────────────────────────────────────────┘
         │
         ▼
  ┌─────────────────────────────────────────────────────────────────┐
  │  L2 Transfers       movements_to_transfers → Vec<Transfer>       │
  │  (stable transfer_id = f(tx_hash, execution_index))              │
  └─────────────────────────────────────────────────────────────────┘
         │
         ▼
  ┌─────────────────────────────────────────────────────────────────┐
  │  L3 Flow            compute_flow_state → FlowState              │
  │  (per (address, asset): gross_in, gross_out, net; flow_hash)     │
  └─────────────────────────────────────────────────────────────────┘
         │
         ▼
  ┌─────────────────────────────────────────────────────────────────┐
  │  L4 Primitives      detect_all(flow, transfers) → Vec<Primitive> │
  │  (Mint, Burn, Exchange, Single/Multi Inflow/Outflow, etc.)        │
  └─────────────────────────────────────────────────────────────────┘
         │
         ▼
  ExecutionOutcome + movements + transfers + flow + primitives
```

- **L0** is the data contract with the chain indexer (HyperSync); L1–L4 are pure, deterministic, in-process.

---

## Are L1, L2, and L3 all needed?

**Yes.** Each layer has a distinct role; you cannot remove one without losing capability or folding its responsibility into another in a messy way.

| Layer | Role | Why it’s needed |
|-------|------|------------------|
| **L1** | Turn raw chain data (tx value, traces, logs) into a single list of **movements** (who moved what, from where, to where). Apply rules: reverted tx → empty, reverted trace → skip, delegatecall/staticcall → no ETH move, ERC20/721 from logs. | This is the only place that interprets chain data into value movements. Without L1 you have no canonical “list of moves” for the tx. |
| **L2** | Attach stable **transfer_id** and expose a **Transfer** type used by L3 and L4. | L3 and L4 operate on `Transfer` and refer to transfers by index/ID. L2 is a thin, explicit step that keeps IDs and ordering consistent. You could merge L2 into L1 (emit Transfer in L1) but that would mix “reconstruction rules” with “ID assignment”; keeping L2 separate keeps L1 focused on “what moved” and L2 on “canonical list with IDs”. |
| **L3** | Aggregate transfers into **FlowState**: per (address, asset) gross in/out and net; plus flow_hash and conservation checks. | L4 primitive detection **depends on FlowState** (e.g. net flows to classify Mint, Burn, Exchange). So L3 is required for L4. It also provides the flow_hash and conservation warnings used by tests and future tooling. |

So: **L1 is required** (only place that builds movements from raw). **L2 is required** as the canonical transfer list and ID assignment used by L3/L4. **L3 is required** because L4 and invariants depend on it. There is no redundant layer.

---

## What’s missing / what needs to be added

### Already present but not wired
- **EngineConfig** (`gas_payer`, `external_boundary`): Defined and exported but **not passed into `run()` or `run_with_primitives()`**. So gas-payer isolation and external-boundary filtering are not applied in the pipeline yet. To add: pass `EngineConfig` into `run`/`run_with_primitives` and use it inside L3/L4 (e.g. when computing flow or classifying primitives).
- **TransferGraph:** Built from transfers, with `connected_components()`. Used only in its own unit test; **not used in the main pipeline or in L4**. If the design is “primitives per connected component” or “causal adjacency,” the pipeline would call `TransferGraph::build_from_transfers` and then run primitive detection per component (or use the graph for ordering); that wiring is not done yet.

### Not implemented (design only or commented)
- **Gas as value-flow:** Gas burn is not modeled as a movement/transfer. So reverted txs show “gas_used” in the outcome but no “gas cost” in flow. Adding it would mean something like: one synthetic movement (gas_payer → burn, amount = gas_used * gas_price) and feeding it into L2/L3 (and possibly L4), with care for meta-txs and gas refunds (EngineConfig.gas_payer).
- **ERC1155:** Log parsing could be extended for TransferSingle/TransferBatch so that L1 emits ERC1155 movements (e.g. same AssetId shape as NFT but with amount). Currently only ERC20 and ERC721 Transfer logs are handled.
- **Optional “attempted” reconstruction:** For reverted txs, a separate path could produce “what would have moved if the tx had not reverted” for debugging, clearly labeled and not mixed with canonical value-flow.

### Operational / product gaps
- **Batch / wallet-level:** The library and `wallet_query` are single-tx. To support “all txs for an address” or “block range” you’d loop over `wallet_enrichment_query` (or similar) results and run the engine per tx; no higher-level aggregation (e.g. wallet-level flow over time) is implemented.
- **Persistence:** No database or store; everything is in-memory. For historical or large-scale analytics you’d add a store and indexing.
- **API / server:** No HTTP or gRPC API; only library and CLI binary.

---

## Summary table

| Area | Status | Notes |
|------|--------|--------|
| HyperSync ingest (L0) | Done | Single-tx bundle + RawTransaction |
| L1 Reconstruction | Done | Movements; reverted tx/trace handling |
| L2 Transfers | Done | Stable IDs, used by L3/L4 |
| L3 Flow | Done | Per-address-asset flow, flow_hash |
| L4 Primitives | Done | 8 kinds + Unclassified |
| ExecutionOutcome | Done | Success/Reverted + gas_used |
| wallet_query binary | Done | Fetches tx, runs pipeline, prints |
| EngineConfig in pipeline | Missing | Config exists, not used in run() |
| TransferGraph in pipeline | Missing | Built in test only |
| Gas as movement | Missing | Outcome has gas_used only |
| ERC1155 | Missing | Only ERC20/721 in L1 |
| Batch/wallet aggregation | Missing | Single-tx only |
| Persistence / API | Missing | Library + CLI only |

L1–L3 are all necessary; none can be removed without losing required behavior.
