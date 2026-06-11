Below is the architecture I would build from the current codebase, with **no state diff** and **no UserOp RPC/indexer dependency**. It uses only normal tx data: transaction, receipt logs, trace/call frames, calldata if available from trace/RPC, gas metadata, and a rich registry.

**Core Principle**
100% correctness means:

> Every emitted final classification is proven by available evidence. If evidence is insufficient, output the strongest lower-level truth: ledger truth, structural candidate, or unknown. Never guess.

So we can still classify aggressively where evidence closes, but we must distinguish:

- `LedgerTruth`: what moved.
- `StructuralTruth`: what shape the flow has.
- `ProtocolTruth`: what protocol action it proves.
- `IntentTruth`: final human/economic meaning.
- `PnLTruth`: economic result under explicit pricing/valuation assumptions.

---

## 1. Current System Baseline

Current repo already has:

```text
RPC tx/trace/logs
  ↓
reconstruction
  ↓
canonical movements/transfers
  ↓
enrichment
  ↓
TVFG
  ↓
conservative L3 classification gates
```

What it does well:
- Reconstructs native/token/NFT/ERC1155 transfers.
- Preserves `frame_index`, `log_index`, movement source, origin uncertainty at transfer level.
- Builds TVFG edges, nodes, deltas, mint/burn, basic roles.
- Separates single ERC-4337 sender/operator from receipt logs.
- Emits `Unknown` rather than pretending swaps/liquidations are implemented.

What is missing:
- TVFG edge does not carry full provenance like `execution_index`, `log_index`, `origin_trace`, `origin_uncertain`.
- Registry is cosmetic only, explicitly “never classification authority.”
- No protocol/action registry.
- No flow scopes.
- No motif schema.
- No PnL layer.
- No final classifier/composer.
- No calldata/event decoding model beyond topic/sighash hints.
- No edge coverage / residual accounting.

---

## 2. Target Architecture

```text
A. Ingestion
  ↓
B. Reconstruction / Normalization
  ↓
C. Evidence Enrichment
  ↓
D. Semantic Registry Resolution
  ↓
E. TVFG Ledger Graph
  ↓
F. Scope Builder
  ↓
G. Motif Detection
  ↓
H. Motif Composition / Intent Classification
  ↓
I. PnL / Economic Attribution
  ↓
J. Final Transaction Classification Report
```

Each layer must be separately testable and must never smuggle conclusions from later layers into earlier ones.

---

# A. Ingestion Layer

**Purpose**
Fetch raw transaction evidence.

Inputs:
- tx hash
- tx metadata: `from`, `to`, `value`, gas, calldata if available
- receipt logs
- call trace
- block metadata: base fee, proposer, timestamp if available

No state diff. No UserOp RPC.

**Current code**
- `src/reconstruction/ingestion`
- `src/reconstruction/trace_rpc`
- `src/reconstruction/boundary.rs`

**Missing**
- Full calldata bytes are not preserved in `ExecutionFrame`; only `sighash` is.
- For registry-powered classification, we need at least:
  - top-level calldata
  - per-frame call input calldata if trace provider gives it
  - output/revert maybe optional

**Add**
```rust
struct ExecutionFrame {
    ...
    input: Option<Bytes>,
    output: Option<Bytes>,
}
```

If full calldata unavailable:
- keep `sighash`
- mark `call_data_status = SelectorOnly`

---

# B. Reconstruction / Normalization Layer

**Purpose**
Convert raw EVM evidence into canonical movements.

Current:
- Native call value
- ERC20 transfers
- ERC721 transfers
- ERC1155 TransferSingle
- WETH deposit/withdraw normalized into mint/burn-style ERC20 movement

**Current code**
- `src/reconstruction/movements`
- `src/reconstruction/transfers.rs`

**Needed before motifs**
TVFG motifs need stronger provenance.

Add to normalized transfer:
```rust
struct TransferEvidence {
    transfer_id: u64,
    execution_index: u32,
    frame_index: Option<usize>,
    trace_address: Vec<u32>,
    log_index: Option<u32>,
    movement_source: MovementSource,
    origin_uncertain: bool,
    emitter: Option<Address>,
    raw_topic0: Option<B256>,
    raw_log_data_hash: Option<B256>,
    call_sighash: Option<[u8; 4]>,
}
```

The current `Transfer` already has many of these. The problem is TVFG drops some of them.

**Rule**
Motif detectors must never depend only on sorted edge position. They need evidence refs.

---

# C. Evidence Enrichment Layer

**Purpose**
Attach all local evidence to each transfer and frame, without classifying final intent.

Current:
- `EnrichedTransfer` has caller, storage owner, sighash, event signature, hints, chain-spec tags.

**Missing**
- decoded event fields
- decoded call fields
- registry match ids
- confidence/evidence status
- transfer provenance

Add:
```rust
struct EnrichedTransfer {
    ...
    evidence: TransferEvidence,
    registry_evidence: Vec<RegistryEvidenceRef>,
}
```

Add frame-level evidence:
```rust
struct EnrichedFrame {
    frame_index: usize,
    address: Address,
    caller: Address,
    sighash: Option<[u8; 4]>,
    input_status: InputStatus,
    registry_matches: Vec<RegistryEvidenceRef>,
}
```

Important:
- Enrichment can say “this event topic matches UniswapV3 Swap.”
- It cannot say “this transaction is a swap.”
- That belongs to motif detection.

---

# D. Semantic Registry Layer

This is the big prerequisite.

Current registry is cosmetic. We need a new registry that is **classification authority only when evidence closes**.

Recommended module:
```text
src/registry/
  mod.rs
  contracts.rs
  selectors.rs
  events.rs
  assets.rs
  pools.rs
  routers.rs
  bridges.rs
  aa.rs
```

## Registry Data Types

### 1. Contract Registry
```rust
struct ContractEntry {
    chain_id: u64,
    address: Address,
    protocol: ProtocolId,
    version: Option<String>,
    role: ContractRole,
    valid_from_block: u64,
    valid_to_block: Option<u64>,
    confidence: RegistryConfidence,
    source: RegistrySource,
}
```

Roles:
- `Router`
- `Aggregator`
- `Pool`
- `Vault`
- `LendingPool`
- `DebtToken`
- `CollateralToken`
- `LPToken`
- `BridgeGateway`
- `BridgeToken`
- `FlashLoanProvider`
- `SettlementContract`
- `Marketplace`
- `Wrapper`
- `PermitHelper`
- `EntryPoint`
- `Paymaster`
- `Unknown`

### 2. Event Registry
```rust
struct EventEntry {
    topic0: B256,
    event_signature: String,
    protocol: ProtocolId,
    action: ProtocolAction,
    contract_roles: Vec<ContractRole>,
    field_schema: EventFieldSchema,
}
```

Actions:
- `Swap`
- `MintLiquidity`
- `BurnLiquidity`
- `Deposit`
- `Withdraw`
- `Borrow`
- `Repay`
- `Liquidate`
- `FlashLoan`
- `BridgeDeposit`
- `BridgeWithdraw`
- `OrderSettled`
- `Transfer`
- `Wrap`
- `Unwrap`

### 3. Selector Registry
```rust
struct SelectorEntry {
    selector: [u8; 4],
    signature: String,
    protocol: ProtocolId,
    action: ProtocolAction,
    contract_roles: Vec<ContractRole>,
    arg_schema: Option<CallArgSchema>,
}
```

Selectors are weaker than events. Use them as supporting evidence unless calldata fully decodes.

### 4. Asset Relationship Registry
This is essential.

```rust
struct AssetRelation {
    chain_id: u64,
    asset: AssetId,
    relation: AssetRelationKind,
    protocol: Option<ProtocolId>,
    controller: Option<Address>,
    underlying: Vec<AssetId>,
    valid_from_block: u64,
    valid_to_block: Option<u64>,
}
```

Relation kinds:
- `NativeWrapper`
- `ERC4626Share`
- `LPShare`
- `DebtToken`
- `CollateralReceipt`
- `RebasingToken`
- `FeeOnTransferToken`
- `BridgeRepresentation`
- `StakedDerivative`
- `Synthetic`
- `Unknown`

This prevents the classic mistake:
- WETH mint = wrap
- aToken mint = lending deposit
- LP mint = liquidity add
- bridge token mint = bridge deposit
- debt burn = repay/liquidation

### 5. Pool Registry
```rust
struct PoolEntry {
    chain_id: u64,
    pool: Address,
    protocol: ProtocolId,
    pool_type: PoolType,
    tokens: Vec<AssetId>,
    fee: Option<u32>,
    factory: Option<Address>,
    created_block: u64,
}
```

Pool types:
- constant product
- concentrated liquidity
- stable swap
- weighted
- hybrid
- settlement/orderbook

### 6. Router / Aggregator Registry
```rust
struct RouterEntry {
    chain_id: u64,
    router: Address,
    protocol: ProtocolId,
    version: Option<String>,
    supported_actions: Vec<ProtocolAction>,
    known_selectors: Vec<[u8; 4]>,
}
```

Used for scope and evidence, not final proof by itself.

### 7. Bridge Registry
Only local classification unless remote evidence exists.

```rust
struct BridgeEntry {
    chain_id: u64,
    bridge: Address,
    protocol: ProtocolId,
    local_action_events: Vec<B256>,
    canonical_asset_map: Vec<(AssetId, AssetId)>,
}
```

Output should be:
- `BridgeDepositLocal`
- `BridgeWithdrawLocal`
not “complete bridge” without remote-chain proof.

### 8. AA Registry
No UserOp RPC. Use tx receipt logs only.

```rust
struct EntryPointEntry {
    chain_id: u64,
    address: Address,
    version: String,
    user_operation_event_topic: B256,
    sender_field: FieldLocation,
    paymaster_field: Option<FieldLocation>,
}
```

This supports:
- single UserOp sender
- multi-UserOp detection
- bundler/operator
- paymaster if visible

It does not prove smart account owner.

---

# E. TVFG Ledger Layer

TVFG should remain the raw value-flow spine.

Current:
```rust
TransactionValueFlow {
  nodes,
  edges,
  deltas,
  roles,
  actor,
  operator,
  gas_payer,
}
```

Needed:
```rust
struct Edge {
    ...
    execution_index: u32,
    log_index: Option<u32>,
    trace_address: Vec<u32>,
    origin_uncertain: bool,
    evidence: TransferEvidence,
}
```

Add transaction-level quality:
```rust
struct TvfgQuality {
    ledger_basis: LedgerBasis, // EventAndTraceOnly
    has_uncertain_origins: bool,
    missing_full_calldata: bool,
    registry_coverage: RegistryCoverage,
}
```

Since no state diff:
```rust
enum LedgerBasis {
    EventAndTraceOnly,
}
```

Do not call this “balance verified.”

---

# F. Scope Builder

Motif detection needs boundaries. Do not run all predicates over the entire transaction blindly.

Add:
```rust
struct FlowScope {
    id: ScopeId,
    kind: ScopeKind,
    edge_ids: BTreeSet<EdgeId>,
    frame_indices: BTreeSet<usize>,
    actor_candidates: Vec<Address>,
    operator_candidates: Vec<Address>,
    evidence_refs: Vec<EvidenceRef>,
    status: ScopeStatus,
}
```

Scope kinds:
- `WholeTransaction`
- `SingleUserOperation`
- `MultiUserOperationUnsupported`
- `RouterCall`
- `MulticallItem`
- `ProtocolEventGroup`
- `FlashLoanEnvelope`
- `BridgeLocal`
- `Unknown`

Without UserOp RPC:
- derive AA scopes from receipt `UserOperationEvent` logs and EntryPoint frames.
- if multiple UserOps and cannot assign edges to each sender, mark `UnsupportedSegmentation`.

Scope is critical for:
- aggregator split routes
- multicalls
- flashloan interiors
- multi-user AA bundles
- independent transfers in one tx

---

# G. Motif Detection Layer

Motif detection should be split into **structural** and **protocol-backed** detectors.

## Motif Output Schema
```rust
struct Motif {
    id: MotifId,
    kind: MotifKind,
    status: MotifStatus,
    confidence: MotifConfidence,
    scope_id: ScopeId,
    actor: Option<Address>,
    counterparties: Vec<Address>,
    input_edges: Vec<EdgeId>,
    output_edges: Vec<EdgeId>,
    fee_edges: Vec<EdgeId>,
    residual_edges: Vec<EdgeId>,
    evidence_refs: Vec<EvidenceRef>,
    registry_refs: Vec<RegistryRef>,
    unknown_reasons: Vec<UnknownReason>,
}
```

Statuses:
- `Proven`
- `Structural`
- `Candidate`
- `Unknown`
- `Unsupported`

Confidence:
- `ProtocolProven`
- `StructurallyClosed`
- `RegistryHinted`
- `Unverified`

## Edge Coverage
Every scope must produce:
```rust
struct EdgeCoverage {
    exclusive: BTreeMap<EdgeId, MotifId>,
    shared_by_envelope: BTreeMap<EdgeId, Vec<MotifId>>,
    residual: BTreeSet<EdgeId>,
    unclassified: BTreeSet<EdgeId>,
}
```

Rule:
- no hidden edge consumption
- overlap only if parent/child envelope relationship is explicit

## Detector Order

### 1. Identity / Wrap Detector
Evidence:
- WETH deposit/withdraw event
- wrapper registry relation
- native edge + minted/burned wrapper edge amount closure

Output:
- `IdentityWrap`
- `IdentityUnwrap`

No registry? Emit `WrapCandidate`, not final identity.

### 2. Linear Transfer Detector
Safe structural motif.

Requires:
- one directional transfer
- no matching reciprocal flow in same scope
- not part of known protocol event group

Output:
- `StructuralTransfer`

### 3. Binary Exchange Detector
Two levels:

`StructuralExchange` requires:
- two assets
- two parties or clear conduit path
- sign-flipped deltas close
- no unexplained residuals on involved assets

`ProtocolSwap` requires additionally:
- pool registry OR swap event
- pool token relation matches assets
- edge refs align with event/call evidence

### 4. Split Swap Detector
Requires:
- one actor input asset
- one output asset
- multiple protocol-backed pool swap motifs
- router/aggregator conduit with near-zero relevant delta
- route edge coverage closes

Without registry:
- only `SplitExchangeCandidate`.

### 5. Multi-Hop Swap Detector
Requires:
- sequence of swap motifs
- intermediate asset continuity
- frame/execution order compatible
- residuals explained as fees/slippage/profit

### 6. RoundTrip / FlashLoan Detector
Structural:
- same asset out and back
- same provider
- ordered borrow before repay
- provider net delta zero or fee-positive

Protocol-proven:
- flashloan event/callback registry evidence

Without protocol evidence:
- `RoundTripStructural`, not `FlashLoan`.

### 7. Liquidity Add/Remove
Requires registry.

Add:
- input assets to pool/vault
- LP/share token mint
- pool/vault registry relation

Remove:
- LP/share burn
- underlying assets out

Without asset relation:
- `MintAgainstAssetCandidate` / `BurnForAssetCandidate`.

### 8. Lending Motifs
Require registry.

Deposit:
- collateral/receipt token relation
- deposit/supply event

Borrow:
- debt token mint or borrow event
- asset out

Repay:
- debt token burn or repay event
- asset in

Withdraw:
- receipt burn
- asset out

Liquidation:
- liquidation event
- debt repay asset
- collateral out
- liquidator actor or beneficiary

Without registry, do not label liquidation.

### 9. Bridge Local Motifs
Require bridge registry/events.

Output only:
- `BridgeDepositLocal`
- `BridgeWithdrawLocal`

No complete cross-chain classification.

### 10. NFT Sale
Requires marketplace/settlement event or very strict structural closure:
- NFT edge
- payment edge
- same buyer/seller pair
- marketplace fee edges explained

Without marketplace evidence:
- `NftPaymentCandidate`.

---

# H. Motif Composition / Final Intent Classification

Motifs are primitives. Final classification composes them.

```rust
struct TransactionClassification {
    primary_intent: IntentKind,
    secondary_intents: Vec<IntentKind>,
    status: ClassificationStatus,
    confidence: ClassificationConfidence,
    motifs: Vec<MotifId>,
    pnl: Option<PnlReport>,
    unresolved: Vec<UnknownReason>,
}
```

Examples:
- `Swap` = one proven/structural exchange.
- `AggregatorSwap` = split/multi-hop swaps with router scope.
- `Arbitrage` = flashloan/roundtrip + cycle + positive PnL.
- `Liquidation` = liquidation motif + collateral/debt edges.
- `PositionOpen` = deposit/LP add/borrow composition.
- `BridgeOut` = bridge deposit local.
- `Batch` = multiple unrelated proven motifs.
- `UnknownComplexFlow` = ledger complete but intent unresolved.

Composition must be deterministic:
- fixed motif priority
- fixed tie breakers
- exact edge coverage
- no “best guess” final label

---

# I. PnL Layer

PnL should not be mixed into motif detection. Motifs explain what happened; PnL measures result.

## PnL Inputs
- actor/economic subject
- token deltas from TVFG
- gas accounting
- price registry/oracle source
- valuation timestamp/block
- known quote assets

No state diff.

## PnL Schema
```rust
struct PnlReport {
    subject: Address,
    basis: PnlBasis,
    token_deltas: Vec<TokenDelta>,
    priced_deltas: Vec<PricedDelta>,
    gas_cost_native: U256,
    gas_cost_usd: Option<Decimal>,
    gross_value: Option<Decimal>,
    net_value_after_gas: Option<Decimal>,
    confidence: PnlConfidence,
    missing_prices: Vec<AssetId>,
}
```

PnL basis:
- `TokenDeltaOnly`
- `UsdAtBlockPrice`
- `NativeAtBlockPrice`
- `UnknownPrice`

For 100% correctness:
- token delta PnL can be exact over event ledger
- USD PnL is valuation, not raw truth
- mark price source and missing prices

## PnL Use Cases
- arbitrage profit
- liquidation profit
- swap slippage estimate
- fee attribution
- after-gas profitability

Gas:
- current `GasAccounting` is metadata.
- PnL can subtract gas from gas payer/economic subject depending attribution policy.
- Do not add gas as TVFG edge unless explicitly modeled later.

---

# J. Final Report

Final output should contain all layers, not one flattened label.

```rust
struct AnalysisReport {
    tx_hash: B256,
    chain_id: u64,

    ledger: TransactionValueFlow,
    ledger_quality: TvfgQuality,

    attribution: AttributionReport,
    registry_coverage: RegistryCoverageReport,

    scopes: Vec<FlowScope>,
    motifs: Vec<Motif>,
    edge_coverage: EdgeCoverage,

    pnl: Option<PnlReport>,
    classification: TransactionClassification,

    unknown_reasons: Vec<UnknownReason>,
}
```

This lets users trust lower layers even when final intent is unknown.

---

## Missing From Current Codebase

Priority order:

1. **Carry full evidence into TVFG edges**
   - `execution_index`
   - `log_index`
   - `origin_trace`
   - `origin_uncertain`
   - movement source
   - raw event/call refs

2. **Replace cosmetic registry with semantic registry**
   - contracts
   - selectors
   - events
   - asset relationships
   - pools
   - routers
   - bridges
   - AA EntryPoints

3. **Add registry resolver**
   - inputs: enriched frames/transfers/logs
   - outputs: `RegistryEvidenceRef`
   - must never silently classify final intent

4. **Add flow scopes**
   - whole tx
   - router/multicall
   - protocol event groups
   - AA single/multi UserOp from receipt logs
   - unsupported segmentation states

5. **Add motif schema**
   - no detectors first, just data model and edge coverage

6. **Add first detectors**
   - identity wrap/unwrap
   - linear transfer
   - strict binary exchange
   - protocol swap
   - roundtrip structural
   - flashloan protocol-proven

7. **Add PnL layer**
   - token delta first
   - gas adjustment
   - optional price source

8. **Add final classifier**
   - deterministic composition
   - no final label without motif proof
   - explicit unknown/unsupported

9. **Golden corpus**
   - fixture txs with exact edge coverage expectations

---

## Development Order

```text
Phase 0: Evidence plumbing
Phase 1: Registry model + resolver
Phase 2: Motif framework + edge coverage
Phase 3: Identity/transfer/exchange motifs
Phase 4: Protocol swaps + split/multihop
Phase 5: Roundtrip/flashloan/arbitrage
Phase 6: Lending/liquidation/positions
Phase 7: Bridges/NFT marketplaces
Phase 8: PnL + final classification
```

Do not build liquidation/position/bridge first. They require registry semantics and will rot if built on shapes alone.

---

## Correctness Policy

Final architecture must enforce:

- If ledger evidence exists, always output ledger.
- If structural motif closes, output structural motif.
- If protocol evidence closes, upgrade to proven protocol motif.
- If protocol evidence missing, do not fail transaction; emit candidate/unknown.
- If scope cannot be segmented, mark unsupported, not guessed.
- If pricing unavailable, output token PnL only.
- If AA owner/signer unavailable, say smart-account sender only.

That gives you the infrastructure posture you want:

> Not just ABI parsing. Not just graph guessing. A layered on-chain truth system that climbs as high as evidence allows and refuses to lie above that.