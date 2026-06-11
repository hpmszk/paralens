# Paralens TVFG & transaction pipeline — canonical engineering spec

**Scope:** Ground truth from `docs/v2/dbg.txt` (runtime outputs) and `src/value_flow/*` + `src/bin/paralens.rs` (code). `docs/v2/problems.md` is treated as **untrusted** except where corroborated.

**Audience:** Production on-chain analytics / audit tooling.

---

## 1. System understanding (ground truth)

### 1.1 End-to-end pipeline (observed + inferred)

| Stage | Responsibility | Evidence |
|--------|-----------------|----------|
| **Input** | Single transaction hash + chain id | CLI `Args` (`paralens.rs`) |
| **Trace / receipt fetch** | Execution tree + logs | Report header: trace source, frame table |
| **Attribution** | Per-frame `from` / `to` / `value`, call type, gas | `Attribution (N frames, M logs, …)` |
| **Movements (L1 ledger)** | Canonical token/native legs with stable ids | `Movements (canonical L1 ledger, n=…)` |
| **L2 enrichment** | Per-transfer: caller, `storage_owner`, sighash, topics, tags | `Transfers + L2 enrichment` |
| **TVFG build** | Graph nodes/edges, roles, actor, invariants | `L3 TVFG`, `Check I-T2` |
| **Reporting** | Human-readable summary | `PARALENS — transaction report` |

**Assumed vs actual**

- **Assumed by some prose in `problems.md`:** `TxContext` carries live ERC-4337 sender/paymaster so `phase5_actor_resolution` uses the AA branch.
- **Actual for `paralens` CLI:** `tx_context_from_attribution` sets `is_eip4337: false` and `aa_sender: None` unconditionally. The AA branch in `build_tvfg` is **dead** for this binary regardless of whether the transaction calls an EntryPoint.

### 1.2 TVFG builder semantics (`build_tvfg`)

**Ordered phases** (`builder.rs`):

1. **`duplicate_guard`** — reject duplicate `transfer_ref`.
2. **`phase1_populate`** — universe of nodes = logical mint/burn sentinels + `hydrate_context_accounts(ctx)` + all sealed ledger endpoints from `EnrichedTransfer`; one edge per enriched row; `by_transfer_ref` map; sort by `(frame_index, transfer_ref)`.
3. **`phase2_deltas_and_flow_stats`** — per-node signed `delta` per lane; `flow_stats` (gross in/out + peer set); `total_minted` / `total_burned` for mint/burn edges.
4. **`phase3_multi_roles`** — heuristic `Role` set from `delta` + gross flow (Conduit / Counterparty / Source / Sink), excluding mint/burn sentinel nodes (forced Source/Sink).
5. **`phase4_identity`** — wrapped-native bytecode + tag/heuristic overlay; may add `Identity` role and `identity_annotations`.
6. **`phase5_actor_resolution`** — if `ctx.is_eip4337`: actor = `aa_sender`, operator = `tx_from` (bundler), gas_payer from paymaster fallback; else actor = gas_payer = `tx_from`. Then **overwrites** actor node’s `roles` to `{Actor}` only.
7. **`phase_post_actor_pinning`** — **strips** all non-sentinel nodes to a **single** role each: actor → `{Actor}` only; mint/burn fixed; identity overlays get `Identity` inserted where applicable. **All prior economic roles on the actor node are discarded.**
8. **`mirror_role_sets`** — copy `node.roles` → `graph.roles`.
9. **`phase6_validate`** — conservation (I4-style), edge bijection vs enrichment, role mirror, role semantics, singleton Actor, identity semantics.

**Observed invariant check in logs:** `Check I-T2 (TVFG edge count vs enrichment): OK` — counts match; this is **structural** alignment with the enrichment stream, not independent balance reconciliation.

### 1.3 Data structures (TVFG)

- **Nodes:** `canonical_address` (ledger party), `roles` (post-pinning, small enum set), `delta: LaneId → I256`, `flow_stats`, edge id sets.
- **Edges:** `from`/`to` node ids, `asset` (lane id), `asset_kind`, `edge_kind`, `amount`, `frame_index`, `mint`/`burn`, `transfer_ref`, `chain_spec_tags`, `evm_storage_host` (audit; **not** substituted into ledger endpoints — documented in `builder.rs`).
- **Logical addresses:** `0x000…0010` mint source, `0x000…0020` burn sink (constants module).
- **`TxContext`:** `tx_from`, `tx_to`, `chain_id`, `is_eip4337`, `aa_sender`, `aa_paymaster`.

---

## 2. Component-level breakdown (Rust view)

### 2.1 `src/bin/paralens.rs`

| Intended | Actual | Failure / inconsistency |
|----------|--------|---------------------------|
| Supply chain-aware `TxContext` for TVFG | `tx_context_from_attribution` hardcodes non-AA | **4337-specific actor/operator/gas_payer logic in `build_tvfg` never runs.** Logs: `operator (4337) none`, `actor` = top-level `tx_from` (bundler) for EntryPoint txs (`0xa468…`, `0x7f51…`). |

### 2.2 `src/value_flow/builder.rs` (TVFG)

| Intended | Actual | Failure / inconsistency |
|----------|--------|---------------------------|
| Ledger-faithful multigraph | One edge per `EnrichedTransfer`; sealed endpoints | Correctness bounded by upstream enrichment (I2 in problems framing). |
| Rich role semantics for analytics | `phase_post_actor_pinning` collapses actor to `{Actor}` only | **Actor node’s `delta` can be large while `roles` claim only “Actor”.** Consumers treating `Role` as economic posture will misread unless they use `delta` / edges. |
| AA support when context set | Implemented in `phase5` | **Inert** for current CLI wiring. |
| Optional `SwapIn` / `SwapOut` / `Fee` | `classify_edge_kind` → `Transfer` / `Wrap` / `Unwrap` only | Enum variants exist (`tvfg.rs` says “reserved for future”) but are **never emitted** today. |
| Phase-6 “economic proof” | Validates internal graph laws | Does **not** prove “sum inputs = sum outputs + fees” in fiat or cross-check balances; validates **encoded transfer mass** vs mint/burn accounting. |

### 2.3 `src/value_flow/tvfg.rs`

Types and `EdgeKind` / `Role` definitions match builder behaviour; doc comments already flag Swap\* as future.

### 2.4 `src/value_flow/traversal.rs`

| Intended | Actual | Failure / inconsistency |
|----------|--------|---------------------------|
| Path search through “transparent” hops | `intermediate_allowed`: `Conduit` **or** `Identity` only | Paths that need `Counterparty` as intermediate will **not** be found (`problems.md` table A: valid concern vs this code). |
| Residual helper | `residual_deltas_stub` | Only **Actor** and **Counterparty** nodes; omits Source/Sink with non-zero Δ — **documented as placeholder** in source. |

### 2.5 Upstream enrichment / movements (not fully audited here)

TVFG is a pure function of `&[EnrichedTransfer]` + `TxContext` + `ChainSpec`. Anything absent from enrichment is absent from the graph (cannot be validated from dbg alone).

---

## 3. Issue classification

### Critical — correctness for stated product goals

| ID | Issue | Evidence |
|----|--------|----------|
| **C1** | **CLI never enables 4337 `TxContext`.** Actor = `tx_from` always; operator unset. | `paralens.rs` `tx_context_from_attribution`; dbg `0xa468…`, `0x7f51…` show bundler as `actor (EOA seat)`, `operator (4337) none` while traces show EntryPoint and smart-wallet frames. |
| **C2** | **Misleading labelling:** output says `actor (EOA seat)` but semantics are “transaction signer / top-level `from`”, not “economic owner”. | Same logs; AA user appears in trace (`0x2ecb…`, `0x5e275c…`) but is not selected as actor. |

### Logical inconsistencies / design hazards

| ID | Issue | Evidence |
|----|--------|----------|
| **L1** | **`Role::Actor` is not composable** with Source/Sink/Counterparty after pinning; contradicts naive “role = economic function”. | `phase_post_actor_pinning` + `validate_actor_singleton`. |
| **L2** | **Traversal** excludes `Counterparty` as hop → false negatives for path motifs. | `traversal.rs` `intermediate_allowed`. |
| **L3** | **`EdgeKind::Swap*` / `Fee` unused** — public enum suggests semantics the builder does not produce. | `classify_edge_kind` + `tvfg.rs` comment. |
| **L4** | **`residual_deltas_stub` incomplete by design** — dangerous if mistaken for full residuals. | `traversal.rs` + comment. |

### Performance / scalability

- **Large traces:** e.g. `0x897984…` — 171 frames, 25 transfers; mostly reporting volume. Cannot be validated from dbg as a bottleneck without profiling — **cannot be validated from provided logs/data** as perf-critical.

### UX / operational

| ID | Issue | Evidence |
|----|--------|----------|
| **U1** | UserOperation hash passed as “tx hash” → `error: empty trace response`. | `dbg.txt` lines 1018–1023. |

### Non-issues or misreadings in external critique

| Claim | Verdict |
|-------|---------|
| Balancer tx `0x1a9c0eed…`: “actor pays ~4.3 ETH, another address receives ~3097 ETH” proving broken economics | **INVALID as stated.** Log amounts are **wei** (e.g. ETH `amount=3097461050399836` ≈ 3.1e15 wei, not 3097 ETH). TVFG shows `0x4838b1…` as **Source** with positive native Δ; `0x57372f…` as **Actor** with −4339795125 wei. The narrative confused **units**. |
| “AA detection is correct” in the sense of populating `is_eip4337` / operator in TVFG | **INVALID for CLI** — those fields are not wired; trace merely shows EntryPoint calls. |
| “Token identity unproven / need on-chain symbol()” for CELL | **UNCERTAIN / product scope** — dbg shows consistent `ERC20(0x26c8af…)` lane; no evidence in logs of wrong contract; claim is generic hardening, not a demonstrated bug. |

---

## 4. Truth filtering (`problems.md` claims)

Legend: **VALID** / **INVALID** / **UNCERTAIN** (cannot validate from provided logs/data).

| Claim | Verdict | Reasoning |
|-------|---------|-----------|
| Actor pinning strips economic roles on actor | **VALID** | Matches `phase_post_actor_pinning` + `validate_actor_singleton`. |
| `classify_edge_kind` only yields Transfer/Wrap/Unwrap | **VALID** | `builder.rs` `classify_edge_kind`. |
| Traversal forbids Counterparty as intermediate | **VALID** | `traversal.rs`. |
| `residual_deltas_stub` drops Source/Sink | **VALID** | `traversal.rs`. |
| AA txs misattribute actor to bundler in production CLI | **VALID** | dbg + hardcoded `TxContext`. |
| UserOp hash causes empty trace | **VALID** | dbg. |
| TVFG ΣΔ checks cannot detect missing real-world transfers | **VALID** | phase6 only sees graph built from enrichment. |
| “3097 ETH” / huge mismatch on `0x1a9c0eed` | **INVALID** | Wei vs ETH misread in critique; dbg internally consistent. |
| “Actor model broken for **all** transaction types” | **INVALID / overstated** | Conflates “signer ≠ beneficiary” (true as a **product** limitation) with incorrect ledger graph for that tx; edges and Δ in dbg align with trace for `0x1a9c0eed`. |
| Multi-user bundle mixing without segmentation | **UNCERTAIN** for this codebase | dbg does not show a multi-UserOp bundle analysis; would need bundle with two senders and explicit requirement. |
| Double-count risk native + WETH mint edge | **PARTIALLY VALID concern** | Same tx shows native `TraceCall` + `0x000…10` mint WETH (`ref=0`/`7` in `0x7f51…`); **not double-count in ΣΔ** if conservation holds, but **downstream consumers** could double-count if they treat both as independent “user deposits” without understanding wrap semantics. |
| “I-T2 = economic reconciliation” | **INVALID** | I-T2 in logs is edge cardinality vs enrichment; not fee balance proof. |

---

## 5. Root cause analysis

### Structural (not symptoms)

1. **Split between implemented AA logic and CLI wiring** — `TxContext` supports AA, but the only production entrypoint shown (`paralens`) **never sets** it → systematic wrong actor for AA bundles **without** failing phase-6 checks.

2. **Single enum channel for orthogonal concerns** — `Role` mixes ledger geometry (Source/Sink), flow shape (Conduit/Counterparty), protocol overlay (Identity), and **process** attribution (Actor). Pinning then **forces** Actor to be exclusive → documented tension in `problems.md` section A/B is **real**.

3. **TVFG = transfer spine, not intent graph** — No first-class UserOp, swap route, or “deal” object; multi-hop swaps exist only as edges. Missing protocol layer is **by design today**, not an accidental bug.

4. **Validation scope** — Phase 6 proves **internal consistency of the constructed artefact**, not “true wallet balances” or “correct beneficiary in law/compliance sense”.

### Hidden coupling

- **Enrichment quality → graph truth ceiling.** I1/I4-style checks assume the enrichment stream is the universe of value movement.
- **Reporting labels (“EOA seat”) → user mental model.** Mismatch causes silent misinterpretation even when edges are right.

---

## 6. Corrected system design (target)

### 6.1 Layered model (recommended)

1. **Ledger layer (current TVFG spine):** sealed endpoints, mint/burn sentinels, per-lane Δ, conservation vs logical mint/burn. **Do not overload `Role::Actor` here.**

2. **Execution attribution layer:** `tx_from`, EntryPoint, **UserOp sender** (from logs or indexed metadata), paymaster, beneficiary hints. **Parallel fields**, not overwriting ledger roles.

3. **Protocol / motif layer:** swaps, liquidations, flash loans — calldata + pool rules + optional pricing — **separate** from `EdgeKind::Transfer`.

### 6.2 Required invariants (suggested contract for “fixed” system)

| Invariant | Description |
|-----------|-------------|
| **INV-A** | If `to` of top-level call matches known EntryPoint AND log `UserOperationEvent` (or equivalent) is present, **`economic_initiator`** MUST be populated from log data or pipeline MUST emit `unsupported: aa_context_missing`. |
| **INV-B** | `Role::Actor` MUST NOT be the sole carrier of net economic posture; either composite roles after pinning **or** consumers MUST use `delta` + `flow_stats` + explicit `initiator` / `signer` fields. |
| **INV-C** | `EdgeKind::Swap*` / `Fee` either populated by deterministic rules **or** removed from public API until implemented. |
| **INV-D** | `residual_deltas_stub` renamed or extended to **all non-zero Δ nodes** if used in production metrics. |

### 6.3 Execution flow (target CLI)

1. Fetch tx + receipt + trace.  
2. Detect EntryPoint / AA **deterministically** (to address + optional log scan).  
3. Build `TxContext` with `is_eip4337`, `aa_sender`, `aa_paymaster` **from chain evidence**, not constants.  
4. Run enrichment → movements → `build_tvfg`.  
5. Emit **separate** human fields: `signer`, `user_operation_sender` (if any), `gas_payer`, `ledger_graph`.  
6. Optional: UserOp hash resolution → message directing users to bundle tx hash (no silent empty trace).

### 6.4 Remove / rewrite / simplify

- **Rewrite:** `tx_context_from_attribution` — must not hardcode AA off.  
- **Simplify (API):** dead `EdgeKind` variants or implement them.  
- **Simplify (semantics):** either drop `phase_post_actor_pinning` role destruction for actor, or stop using `Role` for economics entirely on that node.

---

## 7. Engineering action plan

### P0 — immediate

| Item | Why | If ignored |
|------|-----|------------|
| Wire `TxContext` from real AA detection + `UserOperationEvent` (v0.6 + v0.7) or receipt-level parsing already implied by trace | Unblocks `phase5` AA branch | Forensics on AA txs remain **wrong actor** while checks stay green |
| Clear error when trace empty: distinguish invalid hash vs UserOp-only hash | Ops / UX | Continued “cryptic” failures |
| Audit all call sites of `build_tvfg` for stub `TxContext` | Same bug may exist outside CLI | Silent AA mislabel in other binaries |

### P1 — structural

| Item | Why | If ignored |
|------|-----|------------|
| Split **signer** vs **economic subject** in output model | Aligns product with EVM reality | Recurring false “bugs” when signer ≠ beneficiary |
| Traversal policy: configurable intermediates or graph for “motif path” without polluting ledger roles | Reduces false negatives | Missed paths in swap detection |
| Revisit `phase_post_actor_pinning` vs `validate_actor_singleton` | Today’s invariant **forces** misleading role sets | Continued silent misuse of `Role` |

### P2 — future

| Item | Why |
|------|-----|
| Optional balance diff / state proof layer | Catches non-emitting tokens |
| Token registry / fingerprinting | Supply-chain / spoof resistance |
| Per-UserOp subgraphs in bundles | True multi-user attribution |

---

## 8. Traceability index (dbg ↔ claims)

| Transaction hash (prefix) | Observation |
|---------------------------|-------------|
| `0x897984…` | Large swap-like flow; actor = top-level EOA; I-T2 OK. |
| `0xf9f982…` | Simple 2-leg swap; actor EOA; Δ=0 on actor. |
| `0x1a9c0eed…` | Balancer-style; native in wei; internal ETH to `0x4838…`; roles include Source on recipient — **not** “3097 ETH” bug. |
| `0x7d1583…` | Vault routing; actor = EOA receiving WETH net. |
| `0x1eb80b0c…` | UserOp hash → empty trace. |
| `0xa46873f…` | AA bundle; actor = bundler `0x222a57…`; wallet `0x2ecb…` in trace; operator unset (CLI). |
| `0x7f51d562…` | EntryPoint 0.7; CREATE2; wrapped native tags; actor = bundler `0x508704…`; wallet `0x5e275c…` in movements; operator unset (CLI). |

---

## 9. Explicit unknowns

The following **cannot be validated** from `dbg.txt` + cited Rust alone:

- Performance limits at target QPS, memory per trace, or RPC latency.
- Correctness of enrichment for chains other than examples shown.
- Whether non-`paralens` binaries populate `TxContext` correctly.
- Legal/compliance definition of “beneficial owner” vs any heuristic.

---

*Document version: aligned with `TVFG_BUILDER_VERSION` / `builder_version` **2** in logs and repository state at authoring.*
