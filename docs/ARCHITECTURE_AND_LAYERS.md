# Paralens: Architecture, Layers, and Invariants

> **Full spec:** For every layer, every invariant, and the current primitive and L6 strategy rules, see **[ARCHITECTURE.md](./ARCHITECTURE.md)**.

## What this project does

**Paralens** is a **deterministic value-flow engine** for Ethereum transactions. It:

1. **Ingests** chain data (blocks, logs, traces) from Envio HyperSync.
2. **Reconstructs** every value movement (who sent what, to whom, which asset) from tx value, call traces, and ERC20/721/1155 logs.
3. **Aggregates** movements into a flow state (per-address, per-asset: gross in, gross out, net).
4. **Classifies** transfers into atomic economic primitives (Mint, Burn, Exchange, SingleAssetInflow/Outflow, RoundTripSameAsset, Unclassified).

Outputs are **deterministic** and **ordering-independent** (log/trace order does not change flow_hash or primitives). Reverted transactions produce no movements/transfers/flow; execution outcome and gas are always reported. Everything above Layer 4 (strategy detection, economic modeling, anomaly detection) depends on this pipeline being correct.

---

## Full architecture (data flow)

```
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  EXTERNAL INPUT                                                                          │
│  HyperSync API (blocks, transactions, logs, traces)                                       │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  INGEST + L0 BOUNDARY                                                                    │
│  bundle_from_response() → HypersyncTxBundle                                              │
│  raw_transaction_from_bundle() / raw_transaction_from_hypersync() → RawTransaction         │
│  Logs sorted by log_index; traces sorted depth-first by trace_address                     │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        │  RawTransaction
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L1 RECONSTRUCTION                                                                      │
│  reconstruct_movements(raw) → Vec<Movement>                                             │
│  (reverted tx → []; success → tx value + traces + ERC20/721/1155 logs)                    │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        │  Vec<Movement>
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L2 TRANSFERS                                                                            │
│  movements_to_transfers(movements, tx_hash) → Vec<Transfer>                              │
│  Stable transfer_id = f(tx_hash, execution_index)                                        │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        │  Vec<Transfer>
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L3 FLOW                                                                                 │
│  compute_flow_state(transfers) → FlowState                                               │
│  Per (address, asset): gross_in, gross_out, net; flow_hash; conservation_warnings         │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        │  FlowState, Vec<Transfer>
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  TRANSFER GRAPH (used inside run_with_primitives)                                        │
│  TransferGraph::build_from_transfers(transfers) → connected_components()                 │
│  Primitives are computed per component, then merged and sorted by execution_order        │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        │  FlowState, Vec<Transfer> (per component)
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L4 PRIMITIVES                                                                           │
│  detect_all(flow, transfers, config) → Vec<Primitive>                                    │
│  Mint, Burn, Exchange, RoundTripSameAsset, SingleAssetInflow, SingleAssetOutflow,       │
│  Unclassified. validate_primitive_deltas(flow, transfers, primitives)                     │
└─────────────────────────────────────────────────────────────────────────────────────────┘
                                        │
                                        ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  FINAL OUTPUT (run / run_with_primitives)                                               │
│  ExecutionOutcome, GasAccounting, Vec<Movement>, Vec<Transfer>, FlowState, [Vec<Primitive>] │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## Inputs and outputs by layer

| Layer | Input | Output | Notes |
|-------|------|--------|--------|
| **Ingest** | HyperSync API response (block + tx + logs + traces) | `HypersyncTxBundle` | Optional; can build `RawTransaction` directly. |
| **L0 Boundary** | `HypersyncTxBundle` or raw JSON | `RawTransaction`: `hash`, `from`, `to`, `value`, `gas_used`, `effective_gas_price`, `base_fee`, `status`, `logs`, `traces` | Logs/traces sorted. Failed txs kept for outcome/gas. |
| **L1 Reconstruction** | `RawTransaction` | `Vec<Movement>`: each has `movement_id`, `from`, `to`, `asset`, `amount`, `execution_index`, `call_depth`, `origin` | `status != 1` → `[]`. Assets: NativeEth, Erc20(addr), Nft(addr, id), Erc1155(addr, id). |
| **L2 Transfers** | `Vec<Movement>`, `tx_hash` | `Vec<Transfer>`: same as Movement but with stable `transfer_id` = `movement_id(tx_hash, execution_index)` | Thin wrapper; L3/L4 consume `Transfer`. |
| **L3 Flow** | `Vec<Transfer>` | `FlowState`: `per_address_asset: (Address, AssetId) → FlowEntry{gross_in, gross_out, net}`, `flow_hash`, `conservation_warnings` | Deterministic hash; warnings when sum_net(asset) ≠ 0 (mint/burn). |
| **Transfer graph** | `Vec<Transfer>` | `TransferGraph`; `connected_components()` → `Vec<Vec<usize>>` (transfer indices per component) | Used only inside `run_with_primitives` to run L4 per component. |
| **L4 Primitives** | `FlowState`, `Vec<Transfer>`, `Option<&EngineConfig>` | `Vec<Primitive>`: `kind`, `involved_addresses`, `involved_assets`, `transfer_refs`, `execution_order`, `involved_external_addresses` | Each transfer claimed by at most one primitive; `validate_primitive_deltas` asserts sum(primitive deltas) = flow. |

---

## Type summary

| Type | Where | Meaning |
|------|--------|--------|
| `RawTransaction` | L0 | Hash, from, to, value, gas fields, status, logs, traces. |
| `RawLog` | L0 | address, topics, data, log_index. |
| `RawTrace` | L0 | from, to, value, trace_address, error, trace_type, call_type, created_address. |
| `AssetId` | L1 | NativeEth \| Erc20(Address) \| Nft(Address, U256) \| Erc1155(Address, U256). |
| `Movement` | L1 | from, to, asset, amount, execution_index, call_depth, origin. |
| `Transfer` | L2 | transfer_id, from, to, asset, amount, execution_index, call_depth. |
| `FlowEntry` | L3 | gross_in, gross_out, net (U256, U256, I256). |
| `FlowState` | L3 | per_address_asset, flow_hash, conservation_warnings. |
| `PrimitiveKind` | L4 | Mint, Burn, SingleAssetInflow, SingleAssetOutflow, Exchange, RoundTripSameAsset, Unclassified. |
| `Primitive` | L4 | kind, involved_addresses, involved_assets, transfer_refs, execution_order, involved_external_addresses. |
| `ExecutionOutcome` | Engine | Success { gas_used } \| Reverted { gas_used }. |
| `GasAccounting` | Engine | gas_used, base_fee, priority_fee_per_gas, miner_reward, burned_base_fee (metadata only; not in flow). |

---

## Invariant graph (what is guaranteed)

```
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  GLOBAL INVARIANTS (Layer 4 formal tests + engine assertions)                             │
│  • sum(primitive deltas over all (address, asset)) == flow per_address_asset             │
│  • No transfer claimed by more than one primitive (partition of transfers)               │
│  • classification_hash(flow, primitives, transfers) is deterministic                     │
│  • flow_hash is ordering-independent (log/trace permutation)                             │
└─────────────────────────────────────────────────────────────────────────────────────────┘
         │
         │  depends on
         ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L4 INVARIANTS                                                                           │
│  • detect_all runs in fixed order: Mint → Burn → Exchange → RoundTrip → Inflow → Outflow │
│  • Unclaimed transfers → single Unclassified primitive                                  │
│  • validate_primitive_deltas() panics on mismatch (used in tests and after detect_all)   │
└─────────────────────────────────────────────────────────────────────────────────────────┘
         │
         │  depends on
         ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L3 INVARIANTS                                                                           │
│  • flow_hash = keccak256(canonical encoding of per_address_asset)                         │
│  • conservation_warnings when sum_net(asset) != 0 (mint/burn / non-conservation)         │
└─────────────────────────────────────────────────────────────────────────────────────────┘
         │
         │  depends on
         ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L2 INVARIANTS                                                                           │
│  • transfer_id deterministic from (tx_hash, execution_index)                              │
│  • 1:1 mapping Movement → Transfer (same count, same order)                              │
└─────────────────────────────────────────────────────────────────────────────────────────┘
         │
         │  depends on
         ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L1 INVARIANTS                                                                           │
│  • status != 1 ⇒ movements.len() == 0                                                     │
│  • Each movement: from/to non-zero where applicable; amount > 0 for logs                  │
│  • Traces: skip error, delegatecall, staticcall; selfdestruct/suicide → one movement      │
└─────────────────────────────────────────────────────────────────────────────────────────┘
         │
         │  depends on
         ▼
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│  L0 INVARIANTS                                                                           │
│  • Logs sorted by log_index; traces sorted depth-first by trace_address                  │
│  • RawTransaction is the single contract with the indexer (HyperSync)                    │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## Public API (library)

| Function | In | Out |
|----------|----|-----|
| `run(raw, config)` | `RawTransaction`, `Option<&EngineConfig>` | `(ExecutionOutcome, GasAccounting, Vec<Movement>, Vec<Transfer>, FlowState)` |
| `run_with_primitives(raw, config)` | same | same + `Vec<Primitive>` (per-component, merged, sorted) |
| `reconstruct_movements(raw)` | `&RawTransaction` | `Vec<Movement>` |
| `reconstruct_movements_attempted(raw)` | `&RawTransaction` | `Vec<Movement>` (attempted, for reverted tx debugging) |
| `compute_flow_state(transfers)` | `&[Transfer]` | `FlowState` |
| `detect_all(flow, transfers, config)` | `&FlowState`, `&[Transfer]`, `Option<&EngineConfig>` | `Vec<Primitive>` |
| `validate_primitive_deltas(flow, transfers, primitives)` | refs | panic if sum(primitive Δ) ≠ flow Δ |
| `classification_hash(flow, primitives, transfers)` | refs | `[u8; 32]` |

**Binary:** `wallet_query` — `cargo run --bin wallet_query <tx_hash>` runs the pipeline and prints status, gas, transfers, flow table, and primitives.

---

## Summary

- **Input:** HyperSync (or raw) → **L0** `RawTransaction`.
- **L1:** Raw → **movements** (only for successful txs).
- **L2:** Movements + tx_hash → **transfers** (stable IDs).
- **L3:** Transfers → **flow state** (per-address-asset in/out/net + hash).
- **L4:** Flow + transfers (per connected component) → **primitives** (Mint, Burn, Exchange, etc.).
- **Invariants:** Primitive deltas exactly cover flow; flow hash and classification are deterministic and ordering-independent.
