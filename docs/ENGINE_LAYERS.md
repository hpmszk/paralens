# Engine layers: L0 → L1 → L2 → L3 → L4

This document is the single source of truth for what each layer guarantees, its inputs/outputs, and the meaning of “working model” and accuracy.

---

## Pipeline overview

| Layer | Name | Input | Output | Invariants |
|-------|------|--------|--------|------------|
| **L0** | Boundary | Chain data (tx, logs, traces) | `RawTransaction` | Canonical, sorted logs/traces |
| **L1** | Reconstruction | `RawTransaction` | `Vec<Movement>` | One movement per value event (tx value, trace value, ERC20 Transfer log) |
| **L2** | Transfers | `Vec<Movement>` + tx hash | `Vec<Transfer>` | 1:1 movement→transfer; stable `transfer_id` |
| **L3** | Flow | `Vec<Transfer>` | `FlowState` | Per (address, asset): gross_in, gross_out, net; deterministic flow_hash |
| **L4** | Primitives | `FlowState` + `Vec<Transfer>` | `Vec<Primitive>` | Each transfer in ≥0 primitives (mutual exclusivity); optional Unclassified |

---

## L0 — Boundary

- **Input:** Raw chain / indexer data (transaction, logs, traces).
- **Output:** `RawTransaction` (hash, block_number, tx_index, from, to, value, gas_used, status, logs, traces).
- **Assumptions:** Logs sorted by log_index; traces sorted depth-first by trace_address. Addresses and values normalized (20/32 bytes).
- **Limitations:** Only what the indexer provides (e.g. selfdestruct recipient must be in trace `to` or equivalent).

---

## L1 — Reconstruction

- **Input:** `RawTransaction`.
- **Output:** `Vec<Movement>`. Each movement is (from, to, asset, amount, execution_index, call_depth, origin).

**Movement sources:**

1. **Tx value:** If `raw.value > 0` and `raw.to` and `raw.from` non-zero → one movement (NativeEth).
2. **Traces:** For each trace with non-zero value, no error, and trace_type in `call` | `selfdestruct` | `suicide` | `create`; skip delegatecall/staticcall. `to` = trace.to or trace.created_address. Selfdestruct/force-ETH: when trace has value and type `selfdestruct`/`suicide`, one movement (from → to, NativeEth) is emitted when the trace provides a recipient.
3. **ERC20 Transfer logs:** Topic0 = Transfer(address,address,uint256); amount from data. One movement per log (Erc20(log.address)).

**Assumptions:** ERC20 Transfer has 3+ topics and 32-byte amount in data. No fee-on-transfer inference unless explicitly added (see limitations). NFT/ERC721 not yet parsed (see issue #30).

**Limitations:** Fee-on-transfer tokens: we use log amounts as-is; if the chain emits only one Transfer (sender→receiver, sent amount), the fee burn is not represented unless the contract emits a separate Transfer to zero. Recipient flow can be overstated; net asset delta per counterparty is not preserved for that recipient. See [LIMITATIONS.md](LIMITATIONS.md). Selfdestruct: recipient must appear in trace fields we map to `to`.

---

## L2 — Transfers

- **Input:** `Vec<Movement>`, tx hash (B256).
- **Output:** `Vec<Transfer>`. 1:1 with movements; each transfer has stable `transfer_id = movement_id(hash, execution_index)`.
- **Invariants:** No compression; every movement becomes exactly one transfer. Order preserved by execution_index.

---

## L3 — Flow

- **Input:** `Vec<Transfer>`.
- **Output:** `FlowState`: `per_address_asset: (Address, AssetId) → FlowEntry`, plus `flow_hash`, `conservation_warnings`.

**FlowEntry per (address, asset):**

- `gross_in` = sum of transfer amounts where `t.to == address` and `t.asset == asset`
- `gross_out` = sum of transfer amounts where `t.from == address` and `t.asset == asset`
- `net` = gross_in − gross_out (I256)

**Invariants:** flow_hash is deterministic from canonical serialization of all (addr, asset, gross_in, gross_out, net). conservation_warnings list assets where sum of net across addresses ≠ 0.

---

## L4 — Primitives

- **Input:** `FlowState`, `Vec<Transfer>`.
- **Output:** `Vec<Primitive>`. Each primitive has kind, involved_addresses, involved_assets, transfer_refs (indices into transfer list).

**Invariants:**

- **Mutual exclusivity:** Each transfer index appears in at most one primitive.
- **Full coverage:** Every transfer is either claimed by some primitive or listed in a single Unclassified primitive.
- **Determinism:** Same FlowState + transfers → same primitive set (detector order is fixed).
- **No protocol semantics:** Primitives are defined only by net/gross and transfer structure (e.g. from/to ZERO). No “pool”, “loan”, “liquidation” interpretation.

**Primitive kinds (current):** Mint, Burn, MultiAssetInflow, MultiAssetOutflow, SingleAssetInflow, SingleAssetOutflow, Exchange, RoundTripSameAsset, Unclassified.

**Processing order:** Mint → Burn → MultiAssetInflow → MultiAssetOutflow → SingleAssetInflow → SingleAssetOutflow → Exchange → RoundTripSameAsset; then any unclaimed transfer indices go into one Unclassified primitive.

**Exchange merge:** Exchange primitives that are path-connected through net-zero (relay) addresses are merged into one primitive per swap path (e.g. multi-hop I→R→Pool→R→I yields one Exchange).

**Limitations:** Primitives are currently defined by per-(address, asset) net/gross only. They do not use transfer-graph connectivity (parallel independent behaviors at the same address can be merged into one primitive). Path topology (multi-hop, routers) and cycle splitting are not yet represented (see issues #31, #32). **Gas:** L3 flow is pre-gas; gas is metadata only. Reported PnL must add gas cost externally. See [LIMITATIONS.md](LIMITATIONS.md).

---

## Accuracy and “100%” meaning

- **Working model for any transaction:** For any RawTransaction that passes the boundary, the pipeline produces a deterministic (movements, transfers, flow, primitives). Every transfer is classified into exactly one primitive or Unclassified.
- **In scope:** Correctness of reconstruction from logs/traces we parse; correctness of flow math; mutual exclusivity and coverage of primitives.
- **Out of scope / known limitations:** Fee-on-transfer when only one Transfer event is emitted (L1); selfdestruct when recipient is not in our trace mapping (L0/L1); NFT until AssetId and reconstruction are extended (#30); graph-theoretic partitioning (#31), causal ordering (#32), external boundary (#33), gas-payer isolation (#34).

---

## Architecture diagram (text)

```
Chain / Indexer
       ↓
   L0 Boundary   → RawTransaction (hash, logs, traces, value, from, to, …)
       ↓
   L1 Reconstruction → Vec<Movement>  (from, to, asset, amount, origin)
       ↓
   L2 Transfers  → Vec<Transfer>      (1:1 with movements, transfer_id)
       ↓
   L3 Flow       → FlowState          (per (addr, asset): gross_in, gross_out, net; flow_hash)
       ↓
   L4 Primitives → Vec<Primitive>    (kind, addresses, assets, transfer_refs; exclusive partition)
```
