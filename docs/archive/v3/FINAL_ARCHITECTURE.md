# Paralens — Final Architecture (v3-final)

> Status: canonical. This document **supersedes** `docs/v3/ARCH.md`,
> `docs/v3/L3_COMPLETION_BEFORE_MOTIFS.md`, and `docs/v3/REASONS.md`.
> Where any of those documents disagree with this one, this document wins.
>
> Audience: engineers and auditors. Treat every type definition as a
> normative interface contract. Treat every invariant as a test obligation.

---

## 0. What this system is and is not

Paralens is **on-chain truth infrastructure for a single transaction**.

Given a transaction hash and a set of evidence sources (RPC tx, receipt,
trace, optional balance diff), it produces a single deterministic
artifact — the **Analysis Report** — that:

1. States, with citations, what value moved.
2. States the structural shape of those movements.
3. States which protocol actions are *proven* by registry-grade evidence,
  which are *only structural*, and which are *refused* with a typed reason.
4. States composed transaction-level intent under a deterministic grammar.
5. States economic outcome (PnL) under explicit valuation policy.

It is **not**:

- a multi-transaction analyzer,
- a balance-history reconstructor,
- a portfolio engine,
- a price oracle,
- an MEV intent reader,
- a smart-contract decompiler,
- a label registry that stamps every transaction with a single human label,
- a system that may collapse a structurally closed value-flow pattern to
`Unknown` merely because registry or ABI evidence is absent.

It is **not** an "ABI parser" and not a "graph guesser". It is a layered
truth system that climbs only as high as evidence allows and refuses,
*explicitly and machine-readably*, above that.

---

## 1. Correctness definition (precise)

A claim emitted by the system is **correct** iff it is provable from
declared inputs (raw evidence + a pinned registry snapshot) under the
predicate stated by its layer. The system as a whole is **correct** iff:

1. **Zero silent misclassification.** Every emitted label of any layer
  has a typed `Status` (`Proven` / `StructurallyClosed` / `Candidate` /
   `Refused` / `Unsupported`) and a typed evidence set. No layer is
   permitted to emit a label whose evidence does not satisfy the layer's
   stated predicate.
2. **Zero hidden edge consumption.** Every economic edge in the value
  flow graph is accounted for in exactly one of: a motif's exclusive
   edge set, an explicit envelope-shared set, or a typed residual set.
   `unclassified_edges` is a bug detector: any non-empty set is a test
   failure, not a release valve.
3. **Layer purity.** No layer may smuggle a conclusion from a later
  layer back into an earlier one. Specifically: TVFG must not contain
   protocol-level edge kinds; enrichment must not assert intent;
   structural detection must not require registry evidence.
4. **Refusal completeness.** For every input that the system cannot
  classify at a layer, it emits an explicit `Refused`/`Unsupported`
   record with a `RefusalReason` from the closed enum in §17.
5. **Determinism.** For fixed `(raw_evidence, registry_snapshot_id,
  classifier_version)`, the report is byte-identical (modulo
   machine-only metadata such as wall-clock timestamps, which must not
   appear inside the artifact).

Confidence is not a probability:

- `High` means the claim is closed by either registry-grade protocol
evidence or a declared structural invariant over TVFG/provenance/order.
- `Medium` means the structure is closed only at a coarse level, the
decomposition is ambiguous, or semantic evidence is partial but not
contradictory.
- `Low` means a candidate/hint exists without closure; it may appear in
diagnostics but cannot drive a primary intent.

We do **not** define correctness as "labelling every transaction".
A correct system that emits `Refused(MissingRegistryEvidence)` for an
unsupported protocol is strictly preferred to one that emits a
plausible-but-unproven protocol label.

However, a transaction that satisfies a closed structural predicate
enumerated in this document **must not** collapse to `Unknown` only
because the contracts are unverified, no registry entry matches, and no
ABI can be decoded. It must emit the corresponding structural motif and
intent with `StructurallyClosed` / `PartiallyProven` status. `Unknown`
is allowed only for the portion of the transaction whose structure does
not satisfy any declared predicate.

---

## 2. Out of scope — explicit unsupported claims

The following claims are *never* emitted by the system. They are
declared `Unsupported` with the cited reason if the relevant pattern
is detected:


| Claim                                             | Reason                                                                                                      |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| "Balance after this tx is X"                      | requires multi-tx state; out of scope                                                                       |
| "User received N of fee-on-transfer token"        | requires balance diff; refused unless diff supplied                                                         |
| "Rebasing balance change"                         | same as above                                                                                               |
| "Smart-account owner / signer is X"               | requires account-specific verification; refused                                                             |
| "EIP-2771 trusted forwarder original sender is X" | requires per-forwarder allowlist + verification policy                                                      |
| "Cross-chain bridge completed"                    | requires remote-chain evidence; only `BridgeLocal`                                                          |
| "MEV bundle / private orderflow intent"           | off-chain; unobservable                                                                                     |
| "User intended X" (subjective intent)             | unprovable from on-chain evidence                                                                           |
| "This is a scam / phishing"                       | requires policy/labeling outside this system                                                                |
| "Multi-UserOp bundle attribution per UserOp"      | requires per-UserOp segmentation; emitted as `Unsupported` unless edges are deterministically partitionable |
| "Internal protocol accounting without an event"   | unobservable from event/trace evidence                                                                      |


Adding any new "unverifiable" claim to this list is an architectural
change. Removing one requires a new evidence source (e.g. balance diff)
and an updated layer predicate.

---

## 3. Pipeline (top-down, one-way)

```
L0  Source            raw provider responses               (no logic)
 │
L1  Evidence          deterministic canonical normals
 │                    movements, frames, logs, calldata
 │                    non-value events, gas accounting,
 │                    optional balance diff
 │
L2  Ledger (TVFG)     pure value-flow graph
 │                    nodes, edges, deltas, mint/burn sentinels
 │                    full provenance per edge
 │
L3  Structure         registry-independent scopes + structural
 │                    primitives over TVFG, provenance, and order
 │
L4  Meaning           semantic registry resolution + structural/protocol
 │                    motifs with explicit edge coverage, typed status,
 │                    typed refusal
 │
L5  Composition       deterministic grammar over motifs
 │                    transaction-level Intent with typed status
 │
L6  Economic (PnL)    token-delta and (optionally) priced PnL
 │                    under explicit policies
 ▼
   ANALYSIS REPORT    every layer present, with quality blocks,
                      provenance, and refusals
```

**Strict directionality.** A layer may read only from layers ≤ its own.
The orchestrator (`run_pipeline`) is the only code permitted to compose
layers. Layers do not call siblings. Layers do not call back into earlier
layers; if an earlier layer's evidence is insufficient, the current layer
emits `Refused`/`Unsupported`, never re-fetches.

**No cross-cutting "helper" modules** that mix concerns. Shared
structures (e.g. `EvidenceRef`) live in a `common` crate-internal module
that contains *only* types — no logic.

---

## 4. Cross-cutting contracts

### 4.1 Determinism contract

For inputs `I = (RawTx, Receipt, Trace, BlockMeta, Option<BalanceDiff>)`,
registry snapshot `R`, and classifier version `V`, the function

```
analyze : (I, R, V) -> AnalysisReport
```

is a pure deterministic function. Specifically:

- All container ordering is by stable total order on canonical content.
- No use of `HashMap<_>` for output-shaping containers; use `BTreeMap` /
`BTreeSet` and `Vec` with explicit sort keys.
- No clock, no PRNG, no environment, no global mutable state inside
`analyze`.
- I/O happens only in L0 (provider) and is *not* part of `analyze`'s
domain. The pipeline takes already-fetched `RawTx`/`Receipt`/`Trace`.
- Floating-point arithmetic is forbidden in any value path. Pricing
uses `Decimal` or `U256` ratios.
- Every sort uses an explicit total order with documented tie-breaking.

Determinism is asserted by a property test: for every fixture in the
golden corpus, `analyze(I, R, V)` is computed twice and the byte
representation must be identical.

### 4.2 Traceability contract

Every claim at every layer cites:

- Its **source layer** (`Layer::L1..L6`).
- Its **evidence set**: a typed `Vec<EvidenceRef>` (see §17).
- Where applicable, the **registry entry id** that authorized the upgrade
in confidence.
- The **registry snapshot id** in effect for that classification.
- The **classifier version** that emitted it.

`EvidenceRef` is a closed enum:

```rust
pub enum EvidenceRef {
    Movement(MovementId),
    Edge(EdgeId),
    Frame(FrameIndex),
    Log(LogIndex),
    NonValueEvent(NonValueEventId),
    Selector { frame: FrameIndex, selector: [u8; 4] },
    Registry(RegistryEntryId),
    Scope(ScopeId),
    Motif(MotifId),
    Intent(IntentId),
}
```

There is no free-form `String` evidence. Adding a new evidence source
requires extending this enum. Note that the new architecture has **no
separate `Transfer` concept**: the current code's `Transfer` was a
filtered view over `Movement`; the new architecture's `Movements`
struct (§6.2) carries the same data with non-economic preservation and
removes the parallel type. `MovementId` is the only canonical reference
into normalized value movement evidence.

### 4.3 Refusal contract

Every layer that fails to classify some input emits a `Refused` or
`Unsupported` record with a typed `RefusalReason` (closed enum, §17).

The terminal `AnalysisReport` exposes a `refusals: Vec<Refusal>` field
that aggregates every refusal at every layer. There must be a refusal
record for every:

- non-classified motif candidate,
- residual edge that the motif layer could not assign to a motif but
that *is* economically nonzero,
- registry conflict (two pieces of evidence disagree),
- attribution downgrade (multi-UserOp, smart-account owner, forwarder),
- scope segmentation failure.

A property test asserts the **refusal completeness invariant**: any
`unclassified_edges` set in any motif coverage is empty *or* the
`refusals` set contains a refusal that names every edge in that set.

### 4.4 Extensibility contract

Adding a new protocol must require **only**:

1. New entries in the relevant registry tables (contract, event,
  selector, asset relation, factory, bridge, AA).
2. Optionally, one new motif kind *if* the protocol's flow shape is
  genuinely novel (most are not — they reuse `ProtocolSwap`,
   `LiquidityAdd`, `LiquidityRemove`, `LendingDeposit`, etc.).
3. Test fixtures in the golden corpus.

Adding a protocol must **not** require touching:

- L0/L1 normalization (provider-agnostic).
- L2 TVFG builder (pure value flow).
- L3 structure (transaction-scoped, not protocol-scoped).
- L4 detector framework (extension via registry data, not code).
- L5 composition grammar (unless a genuinely new top-level intent class
appears, which is rare).

If adding a protocol requires more than this, the architecture has
leaked. Treat it as a bug.

### 4.5 Versioning contract

Every artifact carries:

```rust
pub struct ArtifactVersion {
    pub schema_version: u32,
    pub classifier_version: u32,
    pub registry_snapshot_id: RegistrySnapshotId,
    pub builder_versions: BuilderVersions, // per-layer
}
```

Schema changes are **breaking** by default. Backward compatibility is
declared per field at the type level (`#[serde(default)]` with documented
defaults). The ranges of `schema_version` for which a consumer is safe
must be declared in the consumer.

The registry snapshot is content-addressed (e.g. `blake3` over a
canonical byte form) so that two reports with the same snapshot id are
known to have used identical registry data.

---

## 5. L0 — Source layer

**Purpose.** Fetch raw evidence. No logic, no interpretation.

**Inputs.** `tx_hash`, chain provider configuration.

**Outputs.**

```rust
pub struct RawSource {
    pub provider_id: ProviderId,
    pub tx_hash: B256,
    pub raw_tx: RawTx,         // serialized provider response
    pub raw_receipt: RawReceipt,
    pub raw_trace: RawTrace,    // call tracer with logs, full inputs
    pub raw_block: RawBlockMeta,
    pub raw_balance_diff: Option<RawBalanceDiff>, // optional
}
```

**Rules.**

- L0 is the *only* layer permitted to perform I/O.
- L0 responses are cached by `(provider_id, tx_hash)` and content-hashed.
The cache key includes `provider_id` because providers disagree about
trace fidelity.
- L0 does not normalize or repair provider quirks. That is L1's job.

**Cuts from current code.** None. Current `src/reconstruction/ingestion`
and `src/reconstruction/trace_rpc` already fit this contract; they are
renamed under a stricter module boundary in the migration plan (§14).

---

## 6. L1 — Evidence normalization

**Purpose.** Convert provider-quirky raw data into deterministic,
canonical evidence. Provider-agnostic from this point onward.

### 6.1 Inputs and outputs

```rust
pub struct Evidence {
    pub tx: TxEnvelope,                      // hash, from, to, value, calldata, gas, nonce
    pub block: BlockMeta,                    // base fee, timestamp, chain id, number
    pub frames: Vec<Frame>,                  // call tree, DFS-flattened, all bytes preserved
    pub logs: Vec<Log>,                      // canonical logs with attribution
    pub movements: Movements,                // economic + non-economic
    pub gas: GasAccounting,                  // gas used, effective price, base fee
    pub balance_diff: Option<BalanceDiff>,   // optional state-diff evidence
    pub status: ExecutionStatus,             // Success { gas_used } | Reverted { gas_used, reason }
    pub provenance: EvidenceProvenance,      // provider id, fetch metadata
    pub quality: EvidenceQuality,            // see 6.5
}
```

`Frame` and `Log` are provenance-complete:

```rust
pub struct Frame {
    pub frame_index: FrameIndex,            // pre-order DFS rank
    pub trace_address: Vec<u32>,            // from root
    pub call_type: CallType,
    pub from: Address,
    pub to: Option<Address>,                // None for CREATE
    pub created_address: Option<Address>,
    pub value: U256,
    pub gas: u64,
    pub gas_used: u64,
    pub depth: u32,
    pub status: FrameStatus,                // Ok / Reverted { reason }
    pub input: Calldata,                    // see 6.3
    pub output: CalldataOutput,             // see 6.3
    pub log_indices: Vec<LogIndex>,         // logs emitted by this frame
}

pub struct Log {
    pub log_index: LogIndex,                 // receipt order
    pub frame_index: FrameIndex,             // emitting frame
    pub emitter: Address,                    // log.address
    pub storage_host: Address,               // CALL target above any DELEGATECALL
    pub topics: SmallVec<[B256; 4]>,
    pub data: Bytes,
    pub origin_uncertain: bool,              // see 6.4
}
```

### 6.2 Movements

```rust
pub struct Movement {
    pub movement_id: MovementId,             // content-derived
    pub from: Address,
    pub to: Address,
    pub asset: AssetId,
    pub amount: U256,
    pub source: MovementSource,              // TraceValue / Erc20Log / Erc721Log /
                                             // Erc1155Single / Erc1155Batch / WethDeposit /
                                             // WethWithdraw
    pub frame_index: Option<FrameIndex>,
    pub log_index: Option<LogIndex>,
    pub trace_address: Vec<u32>,             // emitter's trace_address
    pub origin_uncertain: bool,
    pub execution_index: u32,                // dense rank after unified merge
    pub call_depth: u16,
    pub host_trace_depth: u32,
    pub execution_caller: Address,
}

pub struct Movements {
    pub economic: Vec<Movement>,             // from != to, amount > 0
    pub non_economic: Vec<NonEconomicMovement>, // self-transfers, zero-amount
}

pub struct NonEconomicMovement {
    pub movement: Movement,
    pub reason: NonEconomicReason,           // SelfTransfer / ZeroAmount
}
```

**Rule.** Self-transfers are **preserved** in `non_economic` with reason.
They never enter the TVFG economic spine but are available to L4
detectors that need them (e.g., NFT marketplace settlement protocols
sometimes emit self-transfers; lending protocols emit zero-amount
transfers as ABI-mandated signals).

### 6.3 Calldata model

Full calldata, when available, is preserved verbatim. Decoded calldata
is a *separate* structure produced by L4 against the registry.

```rust
pub enum Calldata {
    Full(Bytes),
    SelectorOnly([u8; 4]),
    Absent,
}

pub enum CalldataOutput {
    Full(Bytes),
    Absent,
}
```

`SelectorOnly` is set only when the trace provider returned the input
already truncated. It is an evidence-quality fact, not a pretense.
A detector requiring decoded fields must refuse if it sees
`SelectorOnly` for the relevant frame.

### 6.4 `origin_uncertain` (causal-attachment uncertainty)

A log or movement is `origin_uncertain` iff its host frame cannot be
determined deterministically from provider evidence (e.g., a provider
reports logs out of order with traces and the unification pass has to
make a non-unique choice). This flag is set by L1 and **propagates**
through L2 and L4.

A motif detector that requires exact call causality (e.g., flashloan
envelope detection) must refuse with `RefusalReason::OriginUncertain`
if any required edge has `origin_uncertain == true`.

### 6.5 Evidence quality

```rust
pub struct EvidenceQuality {
    pub trace_quality: TraceQuality,
    pub calldata_availability: CalldataAvailability,
    pub balance_diff_available: bool,
    pub log_attribution_complete: bool,
    pub origin_uncertainty_present: bool,
    pub frame_revert_present: bool,
}

pub enum TraceQuality {
    StructLogPlusCallTracer,
    CallTracerOnly,
    PrestateOnly,
    Unknown,
}

pub enum CalldataAvailability {
    FullForAllFrames,
    FullForRootSelectorForChildren,
    SelectorOnlyForAllFrames,
    Mixed,
    Absent,
}
```

These flags propagate to `AnalysisReport.quality` and gate later
classification: e.g., `ProtocolSwap` may not be promoted to `Proven` if
calldata for the swap call is `SelectorOnly` *unless* the canonical
event closes the predicate by itself.

### 6.6 Reverted transactions

Reverts are first-class. EVM semantics are honored: state-changing
movements from reverted frames are not produced. Logs in reverted frames
are not emitted. A reverted top-level transaction has:

- empty `economic` movements,
- empty TVFG economic edges,
- nonzero `gas` (paid by the signer),
- `ExecutionStatus::Reverted { gas_used, reason }`,
- `Intent::TransactionReverted { revert_reason }` at L5.

There is no attempt to "infer what would have happened". A reverted tx
is a fully-classified outcome.

**Cuts from current code.** Current `Transfer.from != to` filter at
construction silently drops self-transfers. This is replaced by
`Movements { economic, non_economic }` so that no evidence is lost.

---

## 7. L2 — Ledger (TVFG)

**Purpose.** Pure value-flow graph. No protocol semantics. No identity
collapse. Every economic edge bijects to one canonical economic
movement. Provenance survives.

### 7.1 Schema

```rust
pub struct TVFG {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: Vec<Edge>,                   // sorted by canonical key
    pub by_address: BTreeMap<Address, NodeId>,
    pub by_movement: BTreeMap<MovementId, EdgeId>,
    pub mint_source: NodeId,                 // synthetic; not 0x0
    pub burn_sink: NodeId,                   // synthetic; not 0x0
    pub total_minted: BTreeMap<LaneId, U256>,
    pub total_burned: BTreeMap<LaneId, U256>,
    pub builder_version: u32,
}

pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: LaneId,                       // keccak256(chain_id || asset_wire)
    pub asset_kind: AssetKind,               // Native / Erc20 / Erc721 / Erc1155
    pub amount: U256,
    pub mint: bool,
    pub burn: bool,
    pub provenance: EdgeProvenance,          // see 7.2
}

pub struct Node {
    pub id: NodeId,
    pub address: Address,
    pub delta: BTreeMap<LaneId, I256>,       // signed net per lane
    pub flow_stats: BTreeMap<LaneId, FlowStats>, // gross in/out + counterparties
    pub outbound: BTreeSet<EdgeId>,
    pub inbound: BTreeSet<EdgeId>,
}
```

### 7.2 Edge provenance

```rust
pub struct EdgeProvenance {
    pub movement_id: MovementId,
    pub source: MovementSource,
    pub frame_index: Option<FrameIndex>,
    pub log_index: Option<LogIndex>,
    pub trace_address: Vec<u32>,
    pub execution_index: u32,
    pub call_depth: u16,
    pub origin_uncertain: bool,
    pub emitter: Option<Address>,
    pub storage_host: Option<Address>,
    pub call_sighash: Option<[u8; 4]>,
}
```

This is the **single biggest correction** to the current TVFG: every
edge carries enough provenance for any motif detector to reason about
causality without re-reading raw RPC responses.

### 7.3 Asset kind is structural, not semantic

`AssetKind` is **structural EVM-level only**:

```rust
pub enum AssetKind { Native, Erc20, Erc721, Erc1155 }
```

There is **no** `WrappedNative` variant. Wrapping is a *semantic*
relationship between two assets, asserted by the asset-relation registry
at L4. A WETH `Transfer` is just an `Erc20`. A WETH `Deposit` is an
`Erc20` mint. The identity collapse is a *projection*, not a property of
the edge.

**Cut from current code.** `EdgeKind { Transfer, Wrap, Unwrap }` and
`AssetKind::WrappedNative` are removed from L2. They live in L4 motif
land. Current `IdentityAnnotation` and `chain_spec_tags` on edges are
likewise removed; ChainSpec wraps move to a registry-resolved L4
annotation.

### 7.4 Mint and burn sentinels

- The mint source and burn sink are synthetic node ids; their `address`
is `Address::ZERO` but their identity is the synthetic node id, not
the address. By-address lookups never resolve `0x0` to these nodes.
- A movement with `from == 0x0` produces an edge `mint_source -> to` with
`mint = true`. A movement with `to == 0x0` produces `from -> burn_sink`
with `burn = true`. ERC-721 burns to `0xdead` are handled by the
asset-relation registry at L4 (the `0xdead` address is a real account
in TVFG; "this is a burn" is a semantic upgrade at L4 if registry
declares the address as a burn address for that asset kind).

### 7.5 Sort order

Edges are sorted by canonical key:

```
(execution_index, frame_index_or_max, log_index_or_max,
 trace_raw_index_or_max, from, to, lane, amount, movement_id)
```

This is the *only* allowed edge ordering. Detectors must not assume any
other order.

### 7.6 Identity collapse projection

A pure read-only projection (no mutation of `TVFG`):

```rust
pub fn project_identity_collapsed(
    tvfg: &TVFG,
    relations: &AssetRelations,
) -> IdentityCollapsedView { ... }
```

`IdentityCollapsedView` collapses `(NATIVE, WRAPPED_NATIVE_OF(NATIVE))`
edges into a single virtual lane and is consumed by `IdentityWrap`
detection and by some PnL policies. It never mutates the TVFG.

### 7.7 L2 invariants (test obligations)

1. **Bijection.** `tvfg.edges.len() == evidence.movements.economic.len()`
  and `by_movement` is a bijection.
2. **Determinism.** Edge `id`s are assigned by sort order *after*
  sorting by canonical key.
3. **Conservation per lane.** For each lane, the sum of signed deltas
  over all real (non-sentinel) nodes equals
   `total_burned[lane] - total_minted[lane]`.
4. **Sentinel exclusivity.** No real address resolves to mint/burn
  sentinels; no sentinel appears in `by_address`.
5. **Provenance survival.** Every field of `MovementProvenance` is
  preserved into `EdgeProvenance` losslessly.

### 7.8 What L2 explicitly does **not** decide

- No protocol annotation.
- No actor election.
- No counterparty election.
- No identity collapse.
- No scope segmentation.
- No mint/burn semantic ("this mint is a vault deposit").

All of those are L3+.

---

## 8. L3 — Structural resolution

**Purpose.** Compute registry-independent transaction structure from
TVFG, edge provenance, execution ordering, frames, and raw logs used only
as opaque ordered evidence. L3 does **not** resolve protocol names, event
signatures, selectors, ABIs, factories, pool roles, token wrappers, or
bridge semantics. L3 also does **not** emit transaction intent.

This is the critical no-registry layer: if a flow shape is provable from
value movement alone, L3 must expose that proof even when the registry is
empty and every contract is unverified.

### 8.1 Inputs and outputs

```rust
pub struct L3Structure {
    pub attribution: AttributionContext,
    pub scopes: ScopeTree,
    pub primitives: Vec<StructuralPrimitive>,
    pub non_value_events: Vec<OpaqueNonValueEvent>,
    pub quality: L3StructuralQuality,
}
```

`L3Structure` is consumed by L4 meaning detectors. The old
registry-backed semantic-resolution shape is split: registry annotation
moves to L4 (§9.2), while attribution facts and deterministic scopes
remain here.

```rust
pub struct StructuralPrimitive {
    pub id: StructuralPrimitiveId,
    pub kind: StructuralPrimitiveKind,
    pub scope_id: ScopeId,
    pub actor: Option<Address>,
    pub participant_nodes: BTreeSet<NodeId>,
    pub lanes: BTreeSet<LaneId>,
    pub edge_ids: BTreeSet<EdgeId>,
    pub ordered_edges: Vec<EdgeId>,
    pub net_deltas: BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    pub invariants: Vec<StructuralInvariant>,
    pub evidence: Vec<EvidenceRef>,
    pub refusal_reasons: Vec<RefusalReason>, // populated only for refused candidates
}

pub enum StructuralPrimitiveKind {
    LinearFlow,
    ExchangeLeg,
    MultiHopRoute,
    ClosedCycle,
    ProfitableClosedCycle,
    RoundTripEnvelope,
    AmbiguousClosedSystem,
    Residual,
}

pub enum StructuralInvariant {
    EdgeClosed,
    LaneClosed,
    OrderedByExecutionIndex,
    NoMintOrBurn,
    UniqueProfitBeneficiary, // same lane only
    SameLaneProfit,
    IntermediateLaneNeutrality,
    NoUnclaimedParticipantEdges,
    OriginCertain,
}
```

Structural primitives are facts about the ledger. `ProfitableClosedCycle`
means "one address has a provable positive same-lane delta inside a
closed ordered cycle"; it does **not** mean "the contracts are AMMs",
"the counterparties are independent markets", or "this was in an MEV
bundle". Those are L4/L5 status and wording choices.

### 8.2 Registry-independent attribution context

```rust
pub struct AttributionContext {
    pub tx_signer: Address,
    pub tx_to: Option<Address>,
    pub gas_payer: Address,                  // always tx_signer for legacy/EIP-1559
    pub account_sender: Option<Address>,     // set only when raw evidence closes without registry
    pub operator: Option<Address>,           // bundler / tx signer when AA scope is active
    pub paymaster: Option<Address>,
    pub authority_subject: Option<Address>,  // for whom this tx executes; downgraded explicitly
    pub authority_status: AuthorityStatus,
    pub beneficiary_candidates: Vec<Address>,
    pub unsupported_reasons: Vec<AttributionUnsupportedReason>,
}

pub enum AuthorityStatus {
    TxSignerOnly,
    SingleUserOperationSender,
    MultipleUserOperationsUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
}
```

**Hard rule.** `tx.from` is the signer/operator. It is **never** the
"economic actor" by default. The economic actor is *scope-scoped*; see
§9.

EntryPoint addresses, version mapping, and the `UserOperationEvent`
schema are looked up via the registry in L4. L3 may preserve opaque log
and frame facts, but it must not recognize AA semantics from hardcoded
topics.

**Cut from current code.** `value_flow/classification.rs` hardcodes
`ENTRYPOINT_V06..09` constants and the `UserOperationEvent` topic. These
constants move to the registry. The classification module itself is
removed (replaced by L3 structure + L4 meaning + L5 composition).

### 8.3 Flow scopes

`FlowScope` is a deterministic segmentation of the transaction. Scopes
form a **tree** (each scope has at most one parent). The tree is rooted
at `WholeTransaction`. Every economic edge belongs to exactly the path
of scopes from `WholeTransaction` down to its deepest scope.

```rust
pub struct ScopeTree {
    pub scopes: BTreeMap<ScopeId, FlowScope>,
    pub root: ScopeId,
    pub edge_to_leaf: BTreeMap<EdgeId, ScopeId>,
}

pub struct FlowScope {
    pub id: ScopeId,
    pub kind: ScopeKind,
    pub parent: Option<ScopeId>,
    pub children: Vec<ScopeId>,
    pub frame_indices: BTreeSet<FrameIndex>,
    pub edge_ids: BTreeSet<EdgeId>,           // edges whose deepest scope is this
    pub log_indices: BTreeSet<LogIndex>,
    pub actor_candidates: Vec<Address>,
    pub operator_candidates: Vec<Address>,
    pub status: ScopeStatus,
    pub evidence: Vec<EvidenceRef>,
}

pub enum ScopeKind {
    WholeTransaction,
    FrameSubtree { root: FrameIndex },
    OrderedComponent { first_edge: EdgeId, last_edge: EdgeId },
    ClosedValueSystem { primitive: StructuralPrimitiveId },
}

pub enum ScopeStatus {
    Established,
    Candidate,
    Refused { reason: RefusalReason },
}
```

#### Scope construction rules (deterministic)

1. Always emit `WholeTransaction` as root.
2. Emit `FrameSubtree` scopes for frame subtrees that own at least one
  economic edge. These are structural frame scopes, not protocol scopes.
3. Emit `OrderedComponent` scopes for connected components in the
  `(node, lane)` incidence graph whose edges form one contiguous or
   monotone execution interval. If a component is interleaved with
   unrelated edges, keep the whole enclosing frame/transaction scope and
   mark the component `Candidate` rather than pretending the order is
   closed.
4. Emit `ClosedValueSystem` scopes for every structural primitive whose
  edge set satisfies `EdgeClosed` and `NoUnclaimedParticipantEdges`.
5. L4 may attach semantic scopes (`SingleUserOperation`, `RouterCall`,
  `ProtocolEventGroup`, `BridgeLocal`) when registry evidence closes
   those predicates. Semantic scopes are recorded in L4 and must refine,
   not contradict, the L3 structural scope tree.

Scopes never overlap by edge (a leaf scope owns each edge). A parent
scope's `edge_ids` field includes only edges that have *no* child scope
(otherwise they are claimed by a deeper scope). The set of all edges
across all scopes equals the set of economic edges in TVFG.

#### Why scopes matter

Motif detection runs per scope. The actor for a scope is elected from
that scope's `actor_candidates`. This is the architectural fix to F2 in
`docs/v2/REDESIGN.md`: "actor" is **scope-scoped**, derived from
attribution and scope kind, not from per-cluster heuristics. A registry-
confirmed router is never an "actor"; L4 records it as a semantic
operator/conduit attached to the enclosing structural scope.

### 8.4 Structural primitive rules

All structural primitive detection is deterministic. Detectors may use
only:

- `TVFG.edges`, `TVFG.nodes[*].delta`, and `flow_stats`,
- `EdgeProvenance` (`execution_index`, frame/log ids, origin certainty),
- L1 frame containment and call depth,
- raw logs as opaque ordered records (`log_index`, `emitter`,
`frame_index`, byte payload preserved but not decoded).

They may not use protocol names, topic signatures, selectors, verified
source, ABI decoding, token symbols, token decimals, prices, or registry
entries.

#### 8.4.1 Closed-system invariant

For a candidate edge set `S` in scope `Q`:

1. `participants(S)` is exactly the set of real endpoints of edges in
  `S`; mint/burn sentinels are illegal unless the primitive explicitly
   allows them.
2. `lanes(S)` is exactly the set of asset lanes touched by `S`.
3. Every economic edge in `Q` that touches any
  `(participant in participants(S), lane in lanes(S))` is either in
   `S` or typed residual with a detector-declared reason.
4. For every lane `l`, the signed sum of deltas over
  `participants(S)` equals zero unless a mint/burn sentinel is
   explicitly admitted by the primitive.
5. The ordered edge list is strictly monotone by `execution_index`;
  equal `execution_index` ties use the canonical L2 edge sort key.
6. If a primitive requires causal ordering (`MultiHopRoute`,
  `ProfitableClosedCycle`, `RoundTripEnvelope`), any required edge with
   `origin_uncertain == true` refuses the primitive with
   `RefusalReason::OriginUncertain`.

This invariant is what prevents "looks like a swap" from consuming only
the convenient edges while ignoring a hidden side payment.

#### 8.4.2 `ExchangeLeg`

Predicate:

- The candidate is edge-closed over exactly two distinct lanes `A` and
`B`.
- There are exactly two non-empty participant sides `U` and `V` such
that the aggregate delta of `U` is `-x A, +y B` and the aggregate
delta of `V` is `+x A, -y B`, with `x > 0`, `y > 0`.
- Any participant not in the two terminal sides is a conduit whose delta
on `A` and `B` is zero inside the candidate.
- The candidate has no mint/burn edge and no untyped residual touching
its participants/lanes.

Side construction is deterministic: for each participant, compute its
two-lane sign vector inside `S`; negative-`A`/positive-`B` nodes join
`U`, positive-`A`/negative-`B` nodes join `V`, zero/zero nodes are
conduits, and every other sign vector refuses with
`RefusalReason::EdgeClosureFailed`.

Output: `StructuralPrimitiveKind::ExchangeLeg`. L4 may later map this
to `StructuralExchange` or upgrade it to `ProtocolSwap` if registry
evidence exists.

#### 8.4.3 `MultiHopRoute`

Predicate:

- There is an ordered sequence of at least two `ExchangeLeg` primitives
`L1..Ln`.
- The output lane of `Li` is the input lane of `Li+1` for every
adjacent pair.
- Intermediate lanes have zero net delta across the route beneficiary
plus conduit set; they are transit assets, not retained output.
- The first leg's input lane and final leg's output lane are distinct.
- The union of legs satisfies the closed-system invariant and
`OrderedByExecutionIndex`.

Output: `StructuralPrimitiveKind::MultiHopRoute`. If no registry exists,
L4 emits `StructuralMultiHopExchange` rather than `UnknownComplexFlow`.

#### 8.4.4 `ClosedCycle`

Predicate:

- There is an ordered sequence of at least two `ExchangeLeg` primitives
`L1..Ln`.
- The output lane of `Li` is the input lane of `Li+1`, and the final
output lane equals the first input lane.
- Every intermediate lane has zero net delta across the route
beneficiary plus conduit set.
- The union of legs satisfies the closed-system invariant and
`OrderedByExecutionIndex`.

Output: `StructuralPrimitiveKind::ClosedCycle`.

#### 8.4.5 `ProfitableClosedCycle`

Predicate:

- `ClosedCycle` holds for base lane `Q`.
- There is exactly one real address `b` with `delta_S(b, Q) > 0`.
- `b` has zero net delta on every other lane touched by `S`.
- The aggregate delta of all non-`b` participants on `Q` is exactly
`-delta_S(b, Q)`.
- No edge in `S` is mint/burn; profit must come from counterparties in
the closed system, not supply creation.
- There are no side losses by `b` in another token. If side losses
exist, emit `ClosedCycle` plus `ResidualReason::SideCostUnpriced`
instead of `ProfitableClosedCycle`.

Profit validation is token-native and exact:

```rust
profit_amount = delta_S(beneficiary, base_lane);
profit_is_proven = profit_amount > 0
    && all_other_route_lane_deltas_for(beneficiary) == 0
    && no_mint_or_burn(S)
    && no_untyped_residual(S);
```

No decimals, symbols, price oracle, event schema, ABI, or registry entry
is needed. Gas-adjusted profit is not claimed here; L6 may compute it
under an explicit policy. If the base lane is the native gas asset, L6
may subtract gas in the same lane without price data. If the base lane
is an ERC-20 and gas is native, "after gas" requires a price policy and
is not a structural fact.

Output: `StructuralPrimitiveKind::ProfitableClosedCycle`. L4 maps this
to `CyclicArbitrage` with `StructurallyClosed` status. If semantic
evidence later proves a flash-loan envelope or known pools, L4 may
upgrade related motifs, but the structural arbitrage classification does
not depend on that upgrade.

#### 8.4.6 `RoundTripEnvelope`

Predicate:

- A provider node sends lane `Q` amount `x` to a borrower/conduit before
receiving lane `Q` amount `y` from the same borrower/conduit, with
`y >= x`.
- The borrow edge is ordered before repay by `execution_index`.
- The provider's net delta on all non-`Q` lanes touched by the envelope
is zero.
- The inner edge set between borrow and repay satisfies edge closure.

Output: `StructuralPrimitiveKind::RoundTripEnvelope`. L4 may emit
`StructuralRoundTrip`; registry evidence can upgrade it to `FlashLoan`.

### 8.5 Edge cases and theoretical limits

- **Rebalancing / treasury shuffling.** TVFG cannot prove that two
addresses are or are not under common ownership. Therefore L3 proves
only the structural fact (`ProfitableClosedCycle`,
`MultiHopRoute`, etc.). L4/L5 may call the no-registry intent
`CyclicArbitrage` only under the system's structural definition:
same-lane profit extracted from a closed cycle. It must not claim
independent markets, MEV bundle membership, or off-chain strategy.
- **Ambiguous decomposition.** If multiple deterministic decompositions
satisfy the same primitive, emit the coarsest closed primitive
(`AmbiguousClosedSystem` or `ClosedCycle`) with all candidate edge
sets cited; do not emit `Unknown`.
- **Fee-on-transfer / rebasing assets.** Event/trace TVFG is the ledger
universe. If balance diff is absent, structural classification may be
emitted, but L6 must refuse actual balance/PnL claims that require
post-transfer balances.
- **Mint/burn loops.** Registry-free cyclic arbitrage excludes mint and
burn. Wraps, vault shares, LP shares, rebasing supply changes, and
bridge representations require L4 semantic evidence before receiving
protocol meaning.
- **Ownership and intent.** Raw value flow alone cannot prove subjective
human intent, private orderflow, searcher identity, or counterparty
independence. The system's high-confidence no-registry claim is a
structural classification, not a mental-state claim.

### 8.6 Non-value events channel

ERC-20 `Approval`, ERC-721 `Approval`/`ApprovalForAll`, ERC-20 Permit,
ERC-1271 signature verification, OperatorSet, ownership transfer events,
and other intent-bearing-but-non-value events are normalized into:

```rust
pub struct OpaqueNonValueEvent {
    pub id: NonValueEventId,
    pub log_index: LogIndex,
    pub frame_index: FrameIndex,
    pub emitter: Address,
    pub topic0: Option<B256>,
    pub data_len: usize,
    pub evidence: Vec<EvidenceRef>,
}
```

L4 semantic detectors consume this channel for `ApprovalGrant`,
`ApprovalRevoke`, `Permit`, etc., after registry/event-schema matching.
These motifs do **not** consume TVFG economic edges
(`input_edges`/`output_edges` are empty); they cite logs only.

This is the fix for the prior architecture's value-flow-only blind spot:
approvals are real on-chain intent and must be classifiable.

### 8.7 L3 structural quality

```rust
pub struct L3StructuralQuality {
    pub ledger_basis: LedgerBasis,           // EventAndTraceOnly | EventTraceAndBalanceDiff
    pub attribution_status: AuthorityStatus,
    pub scope_segmentation: ScopeSegmentation, // Clean | DegradedReasons
    pub origin_uncertainty: OriginUncertaintySummary,
    pub structural_coverage: StructuralCoverageSummary,
    pub unsupported_reasons: BTreeSet<L3UnsupportedReason>,
}
```

`LedgerBasis::EventTraceAndBalanceDiff` is permitted only when
`evidence.balance_diff.is_some()` and balance-diff conservation has
been checked against TVFG deltas. It does *not* require state-diff
validation to succeed; if balance diff is supplied and disagrees, the
quality records the disagreement and the report carries
`Refused(BalanceDiffConflict)` for affected lanes.

---

## 9. L4 — Meaning resolution and motif detection

**Purpose.** Attach meaning to L3 structure. L4 runs registry-backed
semantic resolution and structural/protocol motif detectors over each
`FlowScope`. It emits `Motif` records with explicit edge coverage and a
typed `Status`. It refuses explicitly when evidence does not close.

Registry evidence can upgrade a structural motif to a protocol-proven
motif. Registry absence must never suppress a motif whose L3 structural
primitive is closed.

### 9.1 Motif schema

```rust
pub struct Motif {
    pub id: MotifId,
    pub kind: MotifKind,
    pub status: MotifStatus,
    pub confidence: ClaimConfidence,
    pub scope_id: ScopeId,
    pub actor: Option<Address>,
    pub counterparties: Vec<Address>,
    pub input_edges: Vec<EdgeId>,
    pub output_edges: Vec<EdgeId>,
    pub fee_edges: Vec<EdgeId>,
    pub envelope_shared_edges: Vec<EdgeId>, // edges shared with a parent envelope (e.g. flashloan)
    pub residual_edges: Vec<EdgeId>,        // edges within scope but unexplained by motif (typed)
    pub non_value_events: Vec<NonValueEventId>,
    pub structural_primitives: Vec<StructuralPrimitiveId>,
    pub registry_evidence: Vec<RegistryEntryId>,
    pub evidence: Vec<EvidenceRef>,
    pub provenance: MotifProvenance,
    pub refusal_reasons: Vec<RefusalReason>, // populated only when status is Refused
}

pub enum MotifStatus {
    Proven,                // protocol evidence + edge closure
    StructurallyClosed,    // closure-only; no protocol evidence required for this kind
    Candidate,             // registry hint without closure (rarely emitted; see §9.5)
    Refused,               // typed refusal; edges remain in scope residual
}

pub struct MotifProvenance {
    pub registry_snapshot_id: RegistrySnapshotId,
    pub detector_version: u32,
    pub detector_id: DetectorId,
}
```

### 9.2 Registry-backed semantic resolver

Resolves contracts, events, selectors, asset relations, factories,
bridges, AA EntryPoints, and optional codehash fingerprints. Output is
per-target evidence references. The resolver is enrichment authority,
not correctness authority for closed structural motifs.

```rust
pub struct L4Meaning {
    pub annotations: SemanticAnnotations,
    pub semantic_scopes: BTreeMap<ScopeId, Vec<SemanticScope>>,
    pub motifs: Vec<Motif>,
    pub edge_coverage: BTreeMap<ScopeId, EdgeCoverage>,
    pub quality: L4Quality,
}

pub struct SemanticScope {
    pub scope_id: ScopeId,                  // refines an L3 scope
    pub kind: SemanticScopeKind,
    pub registry_evidence: Vec<RegistryEntryId>,
    pub evidence: Vec<EvidenceRef>,
}

pub enum SemanticScopeKind {
    SingleUserOperation { sender: Address, paymaster: Option<Address> },
    MultiUserOperationUnsupported,
    RouterCall { router: Address },
    MulticallItem { aggregator: Address, item_index: u32 },
    ProtocolEventGroup { protocol: ProtocolId, action_event_log: LogIndex },
    FlashLoanEnvelopeCandidate { provider: Address },
    BridgeLocal { bridge: Address },
}

pub struct SemanticAnnotations {
    pub contracts: BTreeMap<Address, Vec<RegistryEvidenceRef>>,
    pub events: BTreeMap<LogIndex, Vec<RegistryEvidenceRef>>,
    pub frames: BTreeMap<FrameIndex, Vec<RegistryEvidenceRef>>,
    pub assets: BTreeMap<EdgeId, Vec<RegistryEvidenceRef>>,
    pub edges: BTreeMap<EdgeId, Vec<RegistryEvidenceRef>>,
    pub conflicts: Vec<RegistryConflict>,
}

pub struct RegistryEvidenceRef {
    pub entry: RegistryEntryId,
    pub matched_on: RegistryMatchKind,
    pub source: RegistrySourceKind,
    pub confidence: RegistryConfidence,
    pub valid_at: BlockNumber,
}

pub enum RegistryMatchKind {
    ContractAddress,
    CodeHash,
    FactoryDerived { factory: RegistryEntryId },
    EventTopic,
    EventTopicAndEmitterRole { role: ContractRole },
    FunctionSelector,
    AssetRelation,
    PoolComposition,
}

pub enum RegistryConfidence { High, Medium, Low }

pub enum RegistrySourceKind { Authoritative, Curated, Inferred }

pub struct RegistryConflict {
    pub target: AnnotationTarget,           // Edge | Frame | Log | Address
    pub a: RegistryEvidenceRef,
    pub b: RegistryEvidenceRef,
    pub kind: ConflictKind,                 // ProtocolMismatch / RoleMismatch / VersionMismatch
}

pub struct L4Quality {
    pub structural_motifs_without_registry: usize,
    pub unsupported_reasons: BTreeSet<L4UnsupportedReason>,
}
```

The primary build entrypoint is evidence-aware:

```rust
pub fn build_l4_meaning_from_evidence(
    evidence: &Evidence,
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    options: &L4BuildOptions,
) -> L4Meaning;
```

The structural-only helper remains for tests and backwards
compatibility, but production Ethereum mainnet runs must load the
checked-in registry snapshot unless explicitly configured with an empty
registry. In both modes, structural motifs are emitted before semantic
upgrades. Semantic evidence may promote a motif to `Proven`; it may not
erase or weaken a closed structural motif.

#### Confidence rules

- Address match alone → `High` (we asserted it).
- Topic match alone → `Medium` (topics are not unique).
- Topic + emitter is registered with a compatible `ContractRole` → `High`.
- Selector match alone → `Low` (selectors collide and are easily spoofed).
- Selector + emitter address registered → `Medium`.
- Selector + full calldata decode + emitter address registered → `High`.
- Factory-derived (child of a registered factory, optional codehash
agreement) → `High` if codehash matches, `Medium` otherwise.

A `RegistryConflict` blocks any L4 promotion that would have used the
conflicting evidence. The detector emits `Refused(ConflictingEvidence)`
in that case. It does not block a registry-independent structural motif
whose proof does not cite the conflicting registry evidence.

### 9.3 Edge coverage contract

Per scope:

```rust
pub struct EdgeCoverage {
    pub scope_id: ScopeId,
    pub exclusive: BTreeMap<EdgeId, MotifId>,
    pub envelope_shared: BTreeMap<EdgeId, BTreeSet<MotifId>>,
    pub typed_residual: BTreeMap<EdgeId, ResidualReason>,
    pub unclassified: BTreeSet<EdgeId>,     // INVARIANT: must be empty at release
}

pub enum ResidualReason {
    GasLikeFee,
    InternalRouterTransit,
    ApprovalAdjacent,
    OriginUncertainExcluded,
    BalanceDiffConflict,
    KnownUnclassifiableSelfTransfer, // for non-economic preserved edges promoted into a scope
    SideCostUnpriced,
    CounterpartyOwnershipUnproven,
    UnknownButTraced,                // emit refusal in tx-level refusals; edge stays in residual
}
```

**Invariants.**

- Every edge in `scope.edge_ids` appears in **exactly one** of `exclusive`,
`envelope_shared` (with at least one motif id), or `typed_residual`.
- `unclassified` must be empty. Tests fail otherwise.
- A `Motif` with `status == Refused` does **not** put its candidate
edges into `exclusive`; those edges go to `typed_residual` with a
typed `ResidualReason` (often `UnknownButTraced`), and the motif's
`RefusalReason` is mirrored into `AnalysisReport.refusals`.

### 9.4 Detector framework

A detector is a typed predicate over a scope:

```rust
pub trait Detector {
    fn id(&self) -> DetectorId;
    fn version(&self) -> u32;
    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool;
    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput;
}

pub struct DetectorOutput {
    pub motifs: Vec<Motif>,
    pub coverage_claims: Vec<CoverageClaim>, // (edge, exclusive | envelope_shared(parent_motif) | residual)
}
```

Detectors run **in declared priority order**. Edges claimed `exclusive`
by an earlier detector cannot be re-claimed; later detectors must skip
or refuse. Envelope-shared claims (e.g., flashloan inner swap) are
allowed only when the outer motif declares the envelope explicitly.

The orchestrator enforces all coverage invariants before emitting the
report. A coverage violation is a panic in dev and a `Refused` motif at
release with `RefusalReason::CoverageInvariantViolation`.

### 9.5 Detector catalog

For each detector below: **predicate**, **proof requirements**,
**refusal modes**, **status mapping**.

#### 9.5.1 `IdentityWrap` / `IdentityUnwrap`

- **Predicate.** Within a scope, there exists an actor `a` and a
registered native wrapper `w` (registry asset relation
`NativeWrapper`) such that:
  - exactly one edge `a -> w` of asset `NATIVE` of amount `n`
  (or `w -> a` for unwrap),
  - exactly one mint edge `mint_source -> a` of asset `WRAPPED(NATIVE)`
  of amount `n` (or burn `a -> burn_sink` for unwrap),
  - both edges have the same `frame_index` or are deterministically
  paired by the `Deposit`/`Withdrawal` event.
- **Proof requirements.** Asset relation registered as
`NativeWrapper`; matching `Deposit`/`Withdrawal` event from the
registered wrapper contract.
- **Status.** `Proven` when both registry conditions hold; otherwise
`StructurallyClosed` is **not** emitted (we do not guess wrap
semantics without registry confirmation).
- **Refusal.** `MissingAssetRelation` if the asset is not in the
registry; `EventEvidenceMissing` if no `Deposit`/`Withdrawal`.

#### 9.5.2 `LinearTransfer`

- **Predicate.** Single economic edge in a scope between two real nodes,
no matching counter-edge to either party in the same scope, no
registry-claimed protocol action over that edge.
- **Status.** `StructurallyClosed`.
- **Refusal.** `OriginUncertain` if the edge is `origin_uncertain` and
scope is not `WholeTransaction`.

#### 9.5.3 `BinaryExchange`

- **Predicate.** Consumes one L3 `ExchangeLeg` primitive. If an actor is
unique in the enclosing scope, its delta is `-X` of asset `A` and
`+Y` of asset `B`, `A != B`; otherwise the motif records the two
participant sides without electing an actor.
- **Status.**
  - `Proven` (`ProtocolSwap` upgrade) iff additionally:
    - a registered swap event is emitted by a node on the counterparty
    side, and
    - the event's amounts match the leg's `X` and `Y` (within the
    slippage tolerance encoded by the protocol's event schema, which
    for honest pools is zero), and
    - the emitter is registry-confirmed as `Pool` (via
    `ContractAddress`, `FactoryDerived`, or `CodeHash` match).
  - `StructurallyClosed` (`StructuralExchange`) iff the L3
  `ExchangeLeg` closes and no registry evidence upgrades it.
  - `Refused(ConflictingEvidence)` if registry evidence exists but
  contradicts the structural amounts.
- **Notes.** Counterparty equality is asserted on aggregate lane delta,
not on protocol role election. This is valid with an empty registry.

#### 9.5.4 `SplitExchange`

- **Predicate.** Multiple independent `ExchangeLeg` primitives in the
same scope share the same input and output lanes for the actor but
route through disjoint counterparty sets.
- **Status.**
  - `Proven` (`ProtocolSplitSwap`) iff every leg is a `Proven`
  `ProtocolSwap` and the router/aggregator role is registry-confirmed.
  - `StructurallyClosed` (`StructuralSplitExchange`) iff every leg is
  an L3-closed `ExchangeLeg` and the aggregate actor delta is
  `-X A, +Y B`.
- **Refusal.** `LegEvidenceIncomplete`, `CounterpartyAmbiguous`, or
`ScopeSegmentationAmbiguous`. `RouterUnregistered` is never a refusal
for the structural form; it only prevents protocol upgrade.

#### 9.5.5 `MultiHopExchange`

- **Predicate.** Consumes one L3 `MultiHopRoute` primitive: an ordered
sequence of closed exchange legs whose intermediate lanes net to zero
for the beneficiary/conduit set and whose first input lane differs
from final output lane.
- **Status.**
  - `Proven` (`ProtocolMultiHopExchange`) iff every leg upgrades to
  `Proven` `ProtocolSwap` and any semantic router/aggregator evidence
  required by the protocol grammar is present.
  - `StructurallyClosed` (`StructuralMultiHopExchange`) iff the L3
  `MultiHopRoute` closes, even with an empty registry.
- **Refusal.** `InsufficientCausalOrdering`, `OriginUncertain`, or
`LegEvidenceIncomplete`.

#### 9.5.6 `CyclicArbitrage`

- **Predicate.** Consumes one L3 `ProfitableClosedCycle` primitive:
ordered closed exchange legs start and end in the same base lane,
there is exactly one profit beneficiary, the beneficiary has no side
loss on other route lanes, no mint/burn participates, and the closed
edge set has no untyped residual.
- **Profit proof.** `profit_amount = delta(beneficiary, base_lane) > 0`
in raw lane units. This proves token profit before gas. L6 may later
compute after-gas profit under policy.
- **Status.**
  - `StructurallyClosed` (`CyclicArbitrage`) with no registry evidence.
  - `Proven` only when every exchange leg is protocol-proven and any
  enclosing flash-loan/borrow envelope used by the classification is
  also proven.
  - L5 maps mixed structural/protocol evidence to
  `IntentStatus::PartiallyProven`.
- **Residual handling.** If the same cycle exists but side costs are
present or profit is in a different final lane, emit `ClosedCycle`
/ `CyclicExchange` rather than `CyclicArbitrage`.
- **Limits.** The motif proves structural profit extraction. It does
not prove MEV bundle membership, counterparty independence, or
subjective intent.

#### 9.5.7 `RoundTrip` (structural) and `FlashLoan` (proven)

- **Structural predicate.** Consumes one L3 `RoundTripEnvelope`
primitive. A node `p` emits and receives the same asset, equal amount
or fee-positive, with borrow ordered before repay by
`execution_index`; intermediate edges are edge-closed.
- **Status.**
  - `StructurallyClosed` (`StructuralRoundTrip`) iff predicate closes.
  - `Proven` (`FlashLoan`) iff additionally `p` is a registered
  flash-loan provider with a matching `FlashLoan` event/callback.
- **Envelope.** A `FlashLoan` or `StructuralRoundTrip` motif is an
envelope: inner motifs may declare `envelope_shared_edges` covering
the borrow/repay legs.
- **Refusal.** `OriginUncertain` if any required edge is uncertain.

#### 9.5.8 `LiquidityAdd` / `LiquidityRemove`

- **Proof predicate.** Within a `ProtocolEventGroup` semantic scope of a
registered AMM/Vault `AddLiquidity` / `RemoveLiquidity` event:
  - the input asset edges enter a registered pool/vault,
  - a mint of an `LPShare` / `ERC4626Share` / `LPToken` (asset relation
  must be registered) goes to the actor for `Add`,
  - a burn of the same goes from the actor for `Remove`,
  - the registered token-set of the pool matches the assets observed.
- **Status.** `Proven` only.
- **Refusal.** `MissingAssetRelation`, `MissingPoolRegistry`,
`EventEvidenceMissing`.

There is **no** "structurally closed liquidity add"; mint shapes are
ambiguous without asset relations (see `docs/v3/REASONS.md`'s mint
example, which we adopt here).

#### 9.5.9 Lending motifs (`Deposit`, `Withdraw`, `Borrow`, `Repay`, `Liquidate`)

- All `Proven`-only. Each requires the corresponding registered event
and the corresponding asset relations (`CollateralReceipt`,
`DebtToken`).
- `Liquidate` additionally requires the lender's
`LiquidationCall`-style event from a registered lending pool.
- **Refusal.** `MissingAssetRelation` / `EventEvidenceMissing` /
`RoleMismatch`.

#### 9.5.10 `BridgeLocal`

- `BridgeDepositLocal` / `BridgeWithdrawLocal` only.
- Requires registered bridge gateway, registered local action event,
and (for asset-mapped bridges) asset-map agreement with the moved
asset.
- We never emit a `BridgeCompleted` or any cross-chain finality claim.
- **Refusal.** `MissingBridgeRegistry` / `AssetMapMismatch`.

#### 9.5.11 `NftSale`

- Requires a registered marketplace settlement event (Seaport,
LooksRare, Blur, etc.) and matching NFT and payment edges.
- Without a registered marketplace event, structurally closed NFT sales
are rare and ambiguous (could be an OTC); emit
`NftPaymentCandidate` only when:
  - exactly one ERC-721/1155 transfer between two real nodes,
  - exactly one ERC-20/native transfer in the opposite direction
  between the same pair (or via a single registered marketplace
  contract),
  - no other unexplained edges in scope.
- **Status.** `Proven` for marketplace match; `Candidate` for
closed-shape only; otherwise `Refused`.

#### 9.5.12 Approval / Permit motifs

- `ApprovalGrant`, `ApprovalRevoke`, `ApprovalForAllGrant`,
`Permit2SignatureTransfer`, `Erc20Permit`.
- Consume only `NonValueEvent` records (no economic edges).
- **Status.** `Proven` (events are unambiguous when topic schema
matches and emitter is the relevant token contract).
- These motifs may coexist with any value-flow motif in the same
transaction; composition (§10) decides whether they are primary or
secondary intent.

#### 9.5.13 `TransactionReverted`

Emitted iff `evidence.status == Reverted`. No economic edges. Composes
into `Intent::TransactionReverted { revert_reason }` at L5.

### 9.5 Detector ordering

Declared, fixed:

```
1. TransactionReverted               (only if reverted)
2. Approval / Permit motifs
3. IdentityWrap / IdentityUnwrap
4. ProtocolEventGroup-anchored:
   4a. Lending (Deposit, Withdraw, Borrow, Repay, Liquidate)
   4b. LiquidityAdd / LiquidityRemove
   4c. ProtocolSwap (single)
   4d. BridgeLocal
   4e. NftSale
5. RoundTrip / FlashLoan envelope opener
6. CyclicArbitrage from L3 ProfitableClosedCycle
7. ProtocolSplitSwap, ProtocolMultiHopExchange
8. StructuralSplitExchange, StructuralMultiHopExchange
9. StructuralExchange, StructuralRoundTrip
10. LinearTransfer
11. Residual sweep (typed residual reasons; does not emit motifs)
```

A detector higher in the list claims edges before lower ones; lower
detectors operate only on remaining edges. Envelope-shared claims are
the only legal overlap.

### 9.6 Origin-uncertain handling

For each detector, a flag declares whether `origin_uncertain` edges are
permitted in `input_edges` / `output_edges`:


| Detector                  | `origin_uncertain` allowed                                           |
| ------------------------- | -------------------------------------------------------------------- |
| `LinearTransfer`          | yes (still structural)                                               |
| `IdentityWrap*`           | no                                                                   |
| `BinaryExchange` (struct) | yes                                                                  |
| `ProtocolSwap`            | no (causality required for proof)                                    |
| `SplitExchange`           | no for protocol; yes for structural when L3 ordered primitive closes |
| `MultiHopExchange`        | no for protocol; yes for structural when L3 ordered primitive closes |
| `CyclicArbitrage`         | no                                                                   |
| `RoundTrip` (struct)      | no                                                                   |
| `FlashLoan`               | no                                                                   |
| `LiquidityAdd/Remove`     | no                                                                   |
| Lending motifs            | no                                                                   |
| `BridgeLocal`             | no                                                                   |
| `NftSale`                 | no                                                                   |


Violations downgrade `Proven` → `Refused(OriginUncertain)` and edges
fall to `typed_residual` with `ResidualReason::OriginUncertainExcluded`.

---

## 10. L5 — Intent composition

**Purpose.** Compose motifs into transaction-level intent. Deterministic
grammar; no heuristics.

```rust
pub struct Intent {
    pub id: IntentId,
    pub kind: IntentKind,
    pub status: IntentStatus,
    pub confidence: ClaimConfidence,
    pub primary_motifs: Vec<MotifId>,
    pub secondary_motifs: Vec<MotifId>,
    pub actor: Option<Address>,
    pub scope_id: ScopeId,
    pub provenance: IntentProvenance,
}

pub enum IntentKind {
    // Movement-only
    SimpleTransfer,
    BatchTransfer,
    NativeWrapOnly,
    NativeUnwrapOnly,

    // Trading
    Swap,                       // single Proven ProtocolSwap or one StructuralExchange
    AggregatedSwap,             // Protocol or structural split/multi-hop exchange
    StructuralExchangeOnly,     // closed structurally without protocol evidence
    CyclicExchange,             // closed cycle without same-lane profit proof

    // DeFi positions
    LiquidityProvision,
    LiquidityRemoval,
    LendingDeposit,
    LendingWithdraw,
    Borrow,
    Repay,
    Liquidation,                // requires Liquidate motif

    // Combined
    LeveragedPositionOpen,      // grammar: Borrow + LendingDeposit | Borrow + Swap + LendingDeposit
    LeveragedPositionClose,
    Arbitrage,                  // grammar: same-lane profitable closed cycle; flashloan optional

    // Approvals
    ApprovalOnly,
    ApprovalAndAction,          // approvals plus a proven action

    // Bridge
    BridgeOutLocal,
    BridgeInLocal,

    // NFT
    NftPurchase,
    NftSale,
    NftTransfer,

    // Catch-alls
    Batch,                      // multiple unrelated proven motifs
    UnknownComplexFlow,         // ledger complete; intent unresolved
    TransactionReverted,
}

pub enum IntentStatus {
    Proven,                  // every primary motif is Proven
    PartiallyProven,         // primary motifs include StructurallyClosed
    Refused,                 // grammar matched but a required motif refused
    Unsupported,             // grammar inapplicable (e.g. multi-UserOp)
    UnknownComplex,          // no grammar matched; ledger and motifs are present
}
```

### 10.1 Grammar (declarative; deterministic)

The grammar is a fixed list of (name, predicate over scope's motifs)
pairs evaluated in order. The first match wins. Each predicate is a
pure function over the motif set; no global heuristics.

Example predicates (informal, see `composition::grammar.rs` in the
implementation):

- `Arbitrage` ← a `CyclicArbitrage` motif emitted from an L3
`ProfitableClosedCycle`. A `FlashLoan` / `StructuralRoundTrip`
envelope, when present, is secondary evidence, not a precondition.
Status is `Proven` only when every exchange leg and required envelope
are `Proven`; otherwise the no-registry case is `PartiallyProven`
with `High` structural confidence.
- `CyclicExchange` ← a `ClosedCycle` exists but same-lane profit is not
proven because profit is zero, final lane differs, or side costs are
present.
- `LeveragedPositionOpen` ← `Borrow` motif + `LendingDeposit` motif on
same actor in same scope tree, no other primary motifs.
- `AggregatedSwap` ← `ProtocolSplitSwap`, `ProtocolMultiHopExchange`,
`StructuralSplitExchange`, or `StructuralMultiHopExchange` exists.
- `Swap` ← exactly one `ProtocolSwap` or one `StructuralExchange` and
no other primary motif.
- `BatchTransfer` ← all primary motifs are `LinearTransfer` and there
are ≥ 2.
- `Batch` ← multiple unrelated primary motifs.
- `UnknownComplexFlow` ← residual edges of total nonzero economic
weight remain after motif assignment AND no structural/protocol
grammar above matched AND refusal completeness still holds.

The full grammar table is part of `classifier_version`; changing it is
a versioned change.

### 10.2 Multi-UserOp handling

If `attribution.authority_status == MultipleUserOperationsUnsupported`
and edges could not be partitioned per UserOp (i.e.,
`scope_kind == MultiUserOperationUnsupported`), composition emits a
single `Intent { kind: Batch, status: Unsupported, ... }` for the whole
transaction with a refusal reason. Per-UserOp intent is **not** invented.

### 10.3 Composition is deterministic

There is no "best label" tiebreaker. The grammar table is total and
ordered. If two patterns match, the earlier one wins by definition.

---

## 11. L6 — Economic attribution (PnL)

**Purpose.** Quantify outcome under explicit valuation policy. PnL is
**output-only**. Token-native same-lane profit used by
`CyclicArbitrage` is an L3/L4 structural invariant, not a price/PnL
projection. Priced or gas-adjusted PnL never feeds detection or scope
construction.

```rust
pub struct PnL {
    pub subject: Address,                    // economic subject; usually attribution.actor or beneficiary
    pub basis: PnLBasis,
    pub token_deltas: Vec<TokenDelta>,
    pub priced_deltas: Vec<PricedDelta>,     // empty when basis == TokenDeltaOnly
    pub gas_cost_native: U256,
    pub gas_cost_quote: Option<Decimal>,
    pub gross_value: Option<Decimal>,
    pub net_value_after_gas: Option<Decimal>,
    pub policy: PnLPolicy,
    pub missing_prices: Vec<AssetId>,
    pub conflicts: Vec<PnLConflict>,         // when balance diff disagrees
    pub status: PnLStatus,
}

pub enum PnLBasis {
    TokenDeltaOnly,
    QuoteAtBlockPrice { quote: AssetId },
    NativeAtBlockPrice,
}

pub enum PnLStatus { Computed, PartiallyMissingPrices, Refused, Unsupported }

pub struct PnLPolicy {
    pub gas_attribution: GasAttribution,     // ToTxSigner | ToBeneficiary | ToActorWithFallback
    pub price_source: PriceSource,           // declared, content-addressed, version-pinned
    pub valuation_block: BlockNumber,        // typically tx's block
    pub fee_attribution: FeeAttribution,     // ProtocolFeeToCounterparty | NetWithSwap
    pub fot_handling: FoTHandling,           // RefuseUnlessBalanceDiff | EventOnlyBestEffort
    pub rebasing_handling: RebasingHandling, // RefuseUnlessBalanceDiff | EventOnlyBestEffort
}
```

### 11.1 Token-delta PnL

Always computable: per lane, signed sum of in-scope edges adjusted for
the subject. Exact over event/trace ledger universe. Reported as
`TokenDelta`.

### 11.2 Priced PnL

Computed only when `PnLPolicy.price_source` is declared and prices are
available for the relevant assets at the valuation block. Missing
prices are itemized in `missing_prices`; PnL status is then
`PartiallyMissingPrices` (priced PnL still emitted for available
assets).

### 11.3 Gas accounting

Gas is **never** a TVFG edge. It is metadata. The PnL layer subtracts
gas from the configured subject per `GasAttribution`. The default
`ToTxSigner` is conservative; `ToBeneficiary` is permitted for AA
scopes where `paymaster.is_some()`.

### 11.4 Refusal modes

- `RefuseUnlessBalanceDiff` for FoT/rebasing assets without
`balance_diff`.
- `Refused` if `evidence.status == Reverted` (no value moved → no PnL
beyond gas, which is reported separately).

---

## 12. Final Analysis Report

```rust
pub struct AnalysisReport {
    pub version: ArtifactVersion,
    pub tx_hash: B256,
    pub chain_id: u64,
    pub block: BlockMeta,

    pub evidence: EvidenceSummary,           // pointer-only summary; full Evidence available via id
    pub ledger: TVFG,
    pub structure: L3Structure,
    pub meaning: L4Meaning,
    pub intents: Vec<Intent>,                // typically 1 primary; multiple for Batch
    pub pnl: Option<PnL>,
    pub refusals: Vec<Refusal>,              // aggregated across layers
    pub quality: ReportQuality,              // EvidenceQuality + L3StructuralQuality + L4Quality
}

pub struct Refusal {
    pub layer: Layer,
    pub target: EvidenceRef,                 // what was refused (motif, edge, frame, ...)
    pub reason: RefusalReason,
    pub provenance: RefusalProvenance,
}
```

The report is the **only** authoritative output. Consumers read fields,
not free text. There is no "human label" field.

---

## 13. Registry architecture (rules, not rows)

### 13.1 Principle

The registry stores *rules and witnesses*, not exhaustive deployments.
Specifically:

- **Stable, small, hand-curated:** factories, routers, EntryPoints,
bridges, lending pools, native wrappers, marketplace settlement
contracts, asset-relation rules, event/selector schemas,
bytecode/codehash fingerprints.
- **Discovered at evidence-time:** pools (via factory match or codehash
match or registered event-emission + edge-closure), individual LP
tokens (asset relation derived from pool registration), bridge
representation tokens (declared per asset map, not enumerated).
- **Cached, but not authoritative:** observed pools, observed LP tokens.
Cache misses must never downgrade a correct classification.

### 13.2 Schema

```rust
pub struct RegistrySnapshot {
    pub id: RegistrySnapshotId,              // content-hash
    pub built_at: BlockNumber,               // snapshot freshness reference
    pub contracts: Vec<ContractEntry>,
    pub events: Vec<EventEntry>,
    pub selectors: Vec<SelectorEntry>,
    pub asset_relations: Vec<AssetRelation>,
    pub factories: Vec<FactoryEntry>,
    pub bridges: Vec<BridgeEntry>,
    pub aa_entrypoints: Vec<EntryPointEntry>,
    pub fingerprints: Vec<CodeHashFingerprint>,
}

pub struct ContractEntry {
    pub chain_id: u64,
    pub address: Address,
    pub protocol: ProtocolId,
    pub version: Option<String>,
    pub role: ContractRole,
    pub valid_from_block: u64,
    pub valid_to_block: Option<u64>,
    pub source: RegistrySourceKind,
    pub confidence: RegistryConfidence,
}

pub struct EventEntry {
    pub topic0: B256,
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    pub valid_emitter_roles: Vec<ContractRole>,
    pub schema: EventFieldSchema,            // typed; per-field decoder
}

pub struct SelectorEntry {
    pub selector: [u8; 4],
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    pub valid_target_roles: Vec<ContractRole>,
    pub arg_schema: Option<CallArgSchema>,
}

pub struct AssetRelation {
    pub chain_id: u64,
    pub asset: AssetId,
    pub relation: AssetRelationKind,
    pub protocol: Option<ProtocolId>,
    pub controller: Option<Address>,
    pub underlying: Vec<AssetId>,
    pub valid_from_block: u64,
    pub valid_to_block: Option<u64>,
}

pub enum AssetRelationKind {
    NativeWrapper,
    Erc4626Share,
    LpShare { pool: Address },
    DebtToken,
    CollateralReceipt,
    RebasingToken,
    FeeOnTransferToken,
    BridgeRepresentation,
    StakedDerivative,
    Synthetic,
    KnownStableUsd,                          // hint for PnL only; not classification authority
}

pub struct FactoryEntry {
    pub chain_id: u64,
    pub factory: Address,
    pub protocol: ProtocolId,
    pub version: Option<String>,
    pub child_role: ContractRole,            // typically Pool
    pub child_codehash: Option<B256>,        // when deterministic init code
    pub pool_created_event: Option<B256>,
    pub child_token_extraction: ChildTokenExtraction, // how to read token0/token1
}

pub struct BridgeEntry {
    pub chain_id: u64,
    pub bridge: Address,
    pub protocol: ProtocolId,
    pub local_events: Vec<B256>,
    pub asset_map: Vec<(AssetId, AssetId)>,  // local <-> canonical
}

pub struct EntryPointEntry {
    pub chain_id: u64,
    pub address: Address,
    pub version: String,
    pub user_operation_event_topic: B256,
    pub sender_field: FieldLocation,         // topic[2], etc.
    pub paymaster_field: Option<FieldLocation>,
}

pub struct CodeHashFingerprint {
    pub codehash: B256,
    pub role: ContractRole,
    pub protocol: Option<ProtocolId>,
}
```

### 13.3 Resolver

```rust
pub trait RegistryResolver {
    fn resolve_contract(&self, chain_id: u64, address: Address, at: BlockNumber) -> Vec<RegistryEvidenceRef>;
    fn resolve_event(&self, log: &Log) -> Vec<RegistryEvidenceRef>;
    fn resolve_selector(&self, frame: &Frame) -> Vec<RegistryEvidenceRef>;
    fn resolve_asset(&self, asset: AssetId, at: BlockNumber) -> Vec<RegistryEvidenceRef>;
    fn resolve_factory_child(&self, parent: Address, child: Address, codehash: Option<B256>) -> Vec<RegistryEvidenceRef>;
}
```

The resolver is pure; given a `RegistrySnapshot` it is a function. It
emits *all* matching evidence; conflict reduction (§9.2) is centralized.

### 13.4 Storage

The registry is loaded once per process from a content-addressed source
(file, embedded, or remote with content verification). Mutating the
registry mid-pipeline is forbidden; new snapshots require a new run.

### 13.5 What is **not** in the registry

- **Exhaustive pool tables.** Use factories + codehashes + per-tx
evidence. A pool that fails all of (factory child, codehash match,
registered event emission) is not a recognized pool.
- **Token symbols / decimals.** Decimals matter for human display, not
for classification. The registry may carry them as a convenience for
PnL / display layers, but classification predicates do not depend on
them.
- **Price oracles.** PnL's `PriceSource` is configured separately and
must be content-pinned per run.

### 13.6 Discovery rules

For an address `c` observed in the transaction not in the contract
registry:

1. If `c` is a `created_address` of a frame whose target is a registered
  factory, and (optionally) `c.codehash` equals the factory's
   `child_codehash`, register `c` for this run as a `FactoryDerived`
   match with the factory's `child_role`.
2. Else if `c.codehash` is in the codehash fingerprint registry, match
  accordingly.
3. Else if `c` emits an event whose `topic0` is a registered protocol
  action event AND the event's emitter role is permitted by the
   `EventEntry`'s `valid_emitter_roles` AND the move closure agrees,
   match as `EventTopicAndEmitterRole` with `Medium` confidence.
4. Else, no contract-level match; selector and event matches still
  apply but with appropriate confidence reduction (§9.2).

---

## 14. What to cut from the current code (mapping)

This section maps current modules/types to the new architecture and
states what to delete, rename, or move.

### 14.1 Delete outright


| Current item                                                        | Reason                                                                                                                                |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `value_flow::tvfg::EdgeKind` (Wrap/Unwrap variants)                 | Wrap/Unwrap is a motif (L4), not an edge property (L2).                                                                               |
| `value_flow::tvfg::AssetKind::WrappedNative`                        | Same reason; structural asset kind only.                                                                                              |
| `value_flow::tvfg::IdentityAnnotation`                              | Identity is a projection (§7.6), not stored on TVFG.                                                                                  |
| `enrichment::registry` (current cosmetic registry)                  | Replaced by `registry/` (§13).                                                                                                        |
| `enrichment::ProtocolHints` and `chain_spec_tags` on edges          | Replaced by `RegistryEvidenceRef` (§9.2).                                                                                             |
| `value_flow::classification` (entire module)                        | Replaced by L3 structure + L4 meaning + L5 composition.                                                                               |
| EntryPoint / UserOperationEvent constants in `classification.rs`    | Move to `registry::aa`.                                                                                                               |
| `Transfer.from != to` filter at `transfers::movements_to_transfers` | Replaced by `Movements { economic, non_economic }` (§6.2).                                                                            |
| `reconstruction::transfers::Transfer` as a separate type            | Removed; `Movement` is the canonical normalized record. `transfers.rs` collapses into the canonicalization step inside `l1_evidence`. |
| `ChainSpec::default()` callsites                                    | Forbidden; every chain spec must be loaded from registry.                                                                             |
| Free-form `unknown_reasons: Vec<UnknownReason>` strings             | Already typed; ensure refusal codes are sourced only from the closed enum (§17).                                                      |


### 14.2 Rename / relocate


| Current                            | New                                                             |
| ---------------------------------- | --------------------------------------------------------------- |
| `src/reconstruction/`              | `src/l1_evidence/` (movements, frames, logs, calldata, gas)     |
| `src/enrichment/` (minus registry) | folded into `src/l1_evidence/` for canonical normalization only |
| `src/value_flow/`                  | `src/l2_ledger/` (TVFG only; no classification)                 |
| (new) `src/registry/`              | §13                                                             |
| (new) `src/l3_structure/`          | attribution facts, structural scopes, structural primitives     |
| (new) `src/l4_meaning/`            | semantic resolver, detectors, framework, edge coverage          |
| (new) `src/l5_composition/`        | grammar, intent                                                 |
| (new) `src/l6_pnl/`                | PnL                                                             |
| (new) `src/orchestrator.rs`        | `analyze(I, R, V) -> AnalysisReport`                            |


### 14.3 Keep

- `reconstruction::movements` core normalization (it's correct).
- `reconstruction::attribution` call-tree → frame mapping (it's correct;
only its consumers change).
- `reconstruction::trace_rpc::synthesize_raw_traces` (correct).
- `value_flow::builder` core graph construction (with provenance
augmentation and removal of wrap/unwrap edge kinds).

### 14.4 Add

- `Evidence`, `EdgeProvenance`, `OpaqueNonValueEvent`,
`StructuralPrimitive`, `L3Structure`, `RegistrySnapshot`,
`RegistryResolver`, `SemanticAnnotations`, `L4Meaning`,
`AttributionContext`, `ScopeTree`, `EdgeCoverage`, `Motif`,
`Detector`, `Intent`, `PnL`, `AnalysisReport`, `RefusalReason`
(closed enum), `EvidenceRef` (closed enum), `Layer` (closed enum),
`ClaimConfidence` (closed enum).
- `ArtifactVersion` and registry snapshot content hashing.

---

## 15. Build order (strict)

Each phase must be merged with passing tests before the next begins.
Skipping is forbidden.

```
Phase 0   — provenance plumbing
            EdgeProvenance everywhere; non_economic movements preserved;
            tests assert L1→L2 lossless.

Phase 1   — L3 structural core
            AttributionContext from raw tx facts; ScopeTree with
            WholeTransaction, FrameSubtree, OrderedComponent; structural
            primitive engine for LinearFlow, ExchangeLeg,
            MultiHopRoute, ClosedCycle, ProfitableClosedCycle, and
            RoundTripEnvelope. Empty registry fixtures must classify
            closed exchange/cycle cases without Unknown.

Phase 2   — L4 motif framework + structural detectors
            Motif schema, EdgeCoverage, detector framework,
            LinearTransfer, StructuralExchange,
            StructuralSplitExchange, StructuralMultiHopExchange,
            CyclicArbitrage, StructuralRoundTrip,
            TransactionReverted. Tests: empty detector registry leaves no
            unclassified edges; structural golden cases emit motifs.

Phase 3   — registry skeleton + semantic resolver
            Schemas (§13), in-memory loader, content-addressed snapshot
            id, empty data ok. Resolver returns evidence refs and
            conflicts. Tests: empty registry never downgrades structural
            motifs; populated registry deterministically upgrades.

Phase 4   — chain wrapper data and AA EntryPoints in registry
            Replace ChainSpec::default; replace constants in
            classification.rs by registry-driven L4 semantic
            attribution.

Phase 5   — protocol-proven detectors
            Approval/Permit, IdentityWrap/Unwrap, ProtocolSwap,
            ProtocolSplitSwap, ProtocolMultiHopExchange, FlashLoan.
            Envelope edge sharing.

Phase 6   — semantic scopes
            SingleUserOperation/MultiUserOperationUnsupported,
            RouterCall, MulticallItem, ProtocolEventGroup, BridgeLocal
            scope upgrades. Tests: every economic edge has exactly one
            leaf scope and semantic scopes refine L3 structural scopes.

Phase 7   — DeFi positions
            LiquidityAdd/Remove, Lending motifs, Liquidation, NftSale,
            BridgeLocal.

Phase 8   — composition + PnL
            L5 grammar; L6 token-delta and (optional) priced PnL.

Phase 9   — final report + CLI
            AnalysisReport assembled; CLI renders quality, intents,
            refusals.
```

**Out-of-order builds (forbidden examples).** No detector for
`Liquidation` before lending asset relations exist. No `BridgeOutLocal`
before `BridgeRegistry` exists. No protocol-proven `FlashLoan`
classification before the registry-backed provider/event predicate
exists. `CyclicArbitrage` structural intent is intentionally built
before registry integration.

---

## 16. Testing & golden corpus

### 16.1 Property tests

- **Determinism.** For each fixture, two `analyze` calls produce
byte-identical reports.
- **Refusal completeness.** For each fixture, every edge in any
`unclassified` set has a corresponding `Refusal` entry, OR
`unclassified` is empty.
- **Coverage closure.** For each fixture, every economic edge appears
exactly once across all motif coverage maps in the report.
- **Provenance survival.** For each fixture, every edge's
`EdgeProvenance` matches its source movement's fields.
- **No-registry structural closure.** For every fixture whose expected
report contains a closed `ExchangeLeg`, `MultiHopRoute`, or
`ProfitableClosedCycle`, rerun with an empty registry snapshot. The
protocol labels must disappear, but the structural motifs and
structural intents must remain non-`Unknown`.
- **Layer purity (compile-time).** L2 must not depend on `registry`,
`l3_structure`, `l4_meaning`, `l5_composition`, `l6_pnl`. Enforced by
Rust module visibility and by `cargo deny` rules.

### 16.2 Golden corpus

The golden corpus is the system's contract with reality. Each fixture
is a JSON of `(RawSource, RegistrySnapshot, ExpectedReport)`. Required
classes (initial set):

- direct Uniswap V2 swap
- direct Uniswap V3 swap
- Universal Router single swap
- 1inch / 0x split aggregator swap
- multi-hop swap through 3 pools
- no-registry structural multi-hop swap through 3 unverified contracts
- no-registry profitable closed cycle (A→B→A, same-lane profit)
- no-registry profitable closed cycle inside a structural round-trip
envelope
- rebalancing-shaped closed cycle with common-ownership unproven (must
emit structural fact only; no MEV/private-orderflow claim)
- WETH wrap
- WETH unwrap
- ETH→WETH→swap composite
- Aave v3 supply / withdraw / borrow / repay / liquidation
- Compound v3 supply / withdraw / borrow / repay
- ERC-4626 vault deposit / withdraw
- Curve stableswap exchange
- Balancer weighted swap and flashloan
- LP add / remove (Uniswap V2, Uniswap V3 mint/burn, Curve)
- flash-loan arbitrage with internal swaps
- bridge deposit local (Across / CCTP / Hop)
- Seaport / Blur NFT sale with ERC-20 payment
- ERC-4337 single UserOp
- ERC-4337 multi-UserOp bundle (must produce `Unsupported`)
- fee-on-transfer token transfer (must refuse priced PnL without
balance diff)
- rebasing token (must refuse priced PnL without balance diff)
- delegatecall-heavy proxy interaction
- reverted transaction
- batch transfer (multicall of pure transfers)
- approval-only transaction (ERC-20 `approve`)
- approval + swap composite
- self-transfer-only transaction (rare; must classify as
`UnknownComplexFlow` or `LinearTransfer` with non-economic
preservation depending on case)

For each fixture, the expected `AnalysisReport` is hand-authored and
checked into the repo. Drift detection fails CI.

### 16.3 Anti-patterns the corpus must enforce

- A non-Uniswap pool emitting a Uniswap-shaped `Swap` topic must not
upgrade past `Medium` confidence and must not be promoted to `Proven`
unless the emitter is a registered pool.
- A reverted transaction with a swap event embedded in a reverted frame
must not produce a swap motif (events from reverted frames are not in
`Evidence.logs`).
- A cluster of self-transfers emitted by an NFT marketplace must not
inflate any motif's edge set.
- An aggregator's router must never be elected as actor.

---

## 17. Glossary, error taxonomy, refusal codes

### 17.1 Layers

```rust
pub enum Layer { L0, L1, L2, L3, L4, L5, L6 }
```

### 17.2 Closed enums

```rust
pub enum RefusalReason {
    // Evidence
    OriginUncertain,
    SelectorOnlyCalldataInsufficient,
    EventEvidenceMissing,
    BalanceDiffConflict,
    BalanceDiffMissingForFotOrRebasing,

    // Registry
    MissingRegistryEntry,
    MissingAssetRelation,
    MissingPoolRegistry,
    MissingBridgeRegistry,
    MissingFactoryEntry,
    ConflictingEvidence,
    RoleMismatch,
    AssetMapMismatch,

    // Attribution
    MultiUserOperationUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,

    // Scope
    ScopeSegmentationAmbiguous,
    EdgeCannotBePartitioned,
    ScopeOverlapInvariantViolation,

    // Closure
    EdgeClosureFailed,
    CounterpartyAmbiguous,
    LegEvidenceIncomplete,
    SlippageOutOfBounds,
    InsufficientCausalOrdering,
    SideCostUnpriced,
    ProfitNotProven,
    CounterpartyOwnershipUnproven,

    // Composition
    GrammarRequiredMotifRefused,
    GrammarRequiredMotifMissing,
    CompositionAmbiguous,

    // PnL
    PriceUnavailable,
    PriceConflict,
    UnpricedQuoteAsset,

    // Coverage
    CoverageInvariantViolation,

    // Catch-all (must be empty in CI; presence is a bug)
    InternalError,
}
```

```rust
pub enum L3UnsupportedReason {
    MultiUserOperationUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
    AAEntryPointUnregistered,
    BridgeRemoteEvidenceRequired,
}
```

```rust
pub enum L4UnsupportedReason {
    RegistryUnavailable,
    SemanticScopeUpgradeUnavailable,
    ProtocolUpgradeUnavailable,
}
```

```rust
pub enum ClaimConfidence {
    High,   // predicate is closed by protocol proof or structural invariant
    Medium, // closed coarse structure, ambiguous decomposition, or partial semantic support
    Low,    // candidate/hint only; never sufficient for final primary intent
}
```

`InternalError` is reserved for genuine bugs and is asserted absent in
CI on the entire golden corpus.

### 17.3 Definitions

- **Actor (scope-scoped).** The economic subject within a scope, elected
from `actor_candidates` according to the scope kind:
`WholeTransaction` → unique structurally closed beneficiary when one
exists, otherwise tx signer as a candidate only; `SingleUserOperation`
semantic scope → registry-confirmed smart-account sender; `RouterCall`
semantic scope → enclosing structural scope's actor;
`ProtocolEventGroup` semantic scope → the address whose net delta in
the scope is consistent with the event's `from`/`recipient` field.
Never a router, never a pool.
- **Counterparty (scope-scoped).** Address(es) that absorb the actor's
net delta within the scope. Determined per detector predicate.
- **Conduit.** A node within a scope whose net delta on the scope's
primary lanes is zero. Routers are conduits in `RouterCall` semantic
scopes.
- **Envelope.** A motif that contains other motifs (e.g., FlashLoan
envelopes inner Swap motifs). Envelope-shared edges are explicit.

### 17.4 Closed enums you may extend (versioned)

- `IntentKind` — variants enumerated in §10. Extending requires a new
`classifier_version` and at least one grammar predicate that produces
the variant.
- `MotifKind` — variants are exactly the detector outputs in §9.5
(`IdentityWrap`, `IdentityUnwrap`, `LinearTransfer`,
`StructuralExchange`, `ProtocolSwap`, `StructuralSplitExchange`,
`ProtocolSplitSwap`, `StructuralMultiHopExchange`,
`ProtocolMultiHopExchange`, `CyclicExchange`, `CyclicArbitrage`,
`StructuralRoundTrip`, `FlashLoan`, `LiquidityAdd`,
`LiquidityRemove`, `LendingDeposit`, `LendingWithdraw`, `Borrow`,
`Repay`, `Liquidate`, `BridgeDepositLocal`, `BridgeWithdrawLocal`,
`NftSale`, `NftPaymentCandidate`, `ApprovalGrant`, `ApprovalRevoke`,
`ApprovalForAllGrant`, `Permit2SignatureTransfer`, `Erc20Permit`,
`TransactionReverted`). Extending requires a new
`classifier_version` and at least one matching detector.
- `ProtocolAction` — extending requires registry-side updates only.

### 17.5 Closed enums you may **not** extend without architecture review

- `RefusalReason` (above).
- `EvidenceRef`.
- `Layer`.
- `AssetKind` (structural; would require new EVM-level asset class).
- `MotifStatus`, `IntentStatus`, `PnLStatus`, `ClaimConfidence`.

---

## 18. What this architecture explicitly proves

When the system emits a report, the following are guaranteed by
construction (subject to the test suite passing):

1. Every economic value transfer is represented in TVFG with full
  provenance.
2. Every emitted motif label is supported by either (a) a registered
  protocol event of matching schema and emitter role, or (b) a closed
   structural predicate as enumerated in §8.4/§9.5 — never neither.
3. Every economic edge is accounted for in some scope's coverage map;
  any unaccounted-for edge implies a CI failure.
4. The transaction-level intent is the deterministic result of a
  declared, ordered grammar over the motif set; ties do not exist.
5. With an empty registry, any closed `ExchangeLeg`, `MultiHopRoute`,
  `ClosedCycle`, or `ProfitableClosedCycle` remains classifiable as a
   structural motif/intent and must not become `Unknown`.
6. PnL claims either hold under a declared, content-pinned price source
  or are explicitly partial / refused.
7. Ambiguity, conflict, and uncertainty are typed and preserved into
  the report's `refusals` and `quality` fields. Nothing is silently
   dropped.

What this architecture does **not** prove (and never claims):

1. That actual end-of-tx balances match TVFG deltas for FoT/rebasing
  tokens (without balance diff).
2. That a smart-account sender is a particular EOA.
3. That a cross-chain bridge has completed.
4. That an off-chain MEV bundle had a particular intent.
5. That a contract is benign or malicious.
6. That counterparties in a structural arbitrage are economically
  independent of the beneficiary.

These are out of scope and remain so.

---

## 19. One-paragraph summary

Paralens is a one-way, layered transaction analyzer with a strict
correctness contract: every claim is typed, cited, and refusable.
Evidence flows L0→L6; no layer reaches back. The TVFG is pure value
flow. L3 is registry-independent structure: scopes, exchange legs,
multi-hop routes, closed cycles, and profitable same-lane cycles.
Semantics enter at L4 via a registry of *rules* (factories, event
schemas, asset relations, AA EntryPoints, bridges) and a resolver that
emits typed evidence references. Motifs are scoped predicates with
explicit edge coverage; structural and protocol-proven are distinct.
Composition is a deterministic grammar over motifs. PnL is an
output-only economic projection under a content-pinned price policy.
Reverts are first-class; multi-UserOp bundles, FoT/rebasing without
balance diff, smart-account ownership, and cross-chain bridge completion
are explicit `Unsupported`. The guarantee is not "we label everything";
the guarantee is "we never silently mislabel, and we never return
`Unknown` for structurally closed value-flow cases."
