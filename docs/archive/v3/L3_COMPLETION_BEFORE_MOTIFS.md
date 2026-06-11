# L3 Completion Before Motifs

Status: design target for completing the current codebase up to the value-flow graph boundary before building motif detection.

Constraint: no state diff dependency, no UserOperation RPC/indexer dependency. The system may use normal transaction metadata, receipts/logs, call traces, calldata where available, gas metadata, and a locally maintained registry dataset.

## 1. Goal

Finish L3 so motif detection can be developed without later revisiting the ledger/evidence foundation.

Correctness target:

- The ledger graph must faithfully represent every movement reconstructed from available tx/trace/log evidence.
- The graph must carry enough evidence for future motif predicates to prove or refuse classifications.
- The system must never require protocol motif code to go back to raw traces/logs to recover missing provenance.
- If evidence is missing, L3 must encode that fact explicitly.

Non-goal:

- L3 does not classify swaps, liquidations, lending positions, bridges, or arbitrage.
- L3 does not prove state/balance truth beyond event/trace-derived ledger truth.
- L3 does not prove ERC-4337 smart-account owner/signer identity.

## 2. Current Ground Truth

Current live path:

```text
src/reconstruction
  -> canonical movements/transfers
src/enrichment
  -> EnrichedTransfer with frame/caller/storage_owner/sighash/topic/tags/hints
src/value_flow
  -> TransactionValueFlow graph
src/value_flow/classification.rs
  -> conservative L3 classification gates
```

What is already good:

- Native ETH, ERC20, ERC721, ERC1155, WETH deposit/withdraw movements are reconstructed.
- Movements carry `execution_index`, `frame_index`, `log_index`, `origin_trace`, `origin_uncertain`, `movement_source`, and call-depth evidence.
- Transfers preserve most movement provenance.
- TVFG has nodes, directed edges, asset lanes, amount, mint/burn flags, per-lane node deltas, gross flow stats, logical mint/burn sentinels, and one actor node.
- TVFG avoids collapsing token bearer `from`/`to` into delegatecall `storage_owner`.
- Single ERC-4337 UserOperation receipt logs can populate `TxContext`; multi-UserOp bundles fail closed as unsupported in classification gates.
- Current L3 classification emits mostly `Unknown`/`Partial`, which is correct for missing motifs.

What is not complete:

- TVFG `Edge` drops key provenance that exists on `Transfer`.
- Registry data is currently cosmetic and explicitly not classification authority.
- `ChainSpec::default()` leaves wrapper identity detection mostly inert in CLI runs.
- No semantic registry resolver exists.
- No flow-scope model exists.
- No L3 quality contract exists beyond builder invariants.
- No edge coverage/residual contract exists.
- Current actor fields are insufficient for future authority-sensitive motifs.
- Current classification gates are useful diagnostics, not final architecture.

## 3. Required L3 Data Contract

Before motifs, the L3 output must be a single durable artifact:

```rust
pub struct L3Artifact {
    pub tx: TxEvidence,
    pub attribution: AttributionContext,
    pub registry: RegistryResolution,
    pub tvfg: TransactionValueFlow,
    pub scopes: Vec<FlowScope>,
    pub quality: L3Quality,
}
```

Motif detection must consume only `L3Artifact`, never raw RPC responses.

## 4. Reconstruction Requirements

The reconstruction layer must continue to own raw evidence normalization.

Required movement/transfer truth:

- Every reconstructed value movement has a stable ID.
- Every movement has deterministic ordering.
- Every movement records whether it came from trace/native value or receipt log.
- Every movement records uncertainty when frame/log attachment is not exact.
- Self-transfers are currently filtered from `Transfer`; before motifs this must be revisited.

Required change:

- Do not permanently discard self-transfers at the evidence layer. They may carry protocol accounting or NFT marketplace semantics. If they remain filtered from economic deltas, preserve them in a side-channel `ignored_movements` / `non_economic_movements` list with reasons.

Correct invariant:

- `movements_all = movements_economic + movements_ignored`, with reasoned losslessness.

## 5. Enriched Transfer Requirements

`EnrichedTransfer` must become the complete bridge between reconstruction and TVFG.

Add:

```rust
pub struct TransferEvidence {
    pub transfer_id: u64,
    pub execution_index: u32,
    pub frame_index: Option<usize>,
    pub log_index: Option<u32>,
    pub trace_raw_index: Option<u32>,
    pub origin_trace: Vec<u32>,
    pub origin_uncertain: bool,
    pub movement_source: MovementSource,
    pub host_trace_depth: u32,
    pub execution_caller: Address,
}
```

Add to `EnrichedTransfer`:

```rust
pub evidence: TransferEvidence,
pub registry_refs: Vec<RegistryEvidenceRef>,
```

Rules:

- Existing `transfer_ref` is an index into enriched rows; it is not enough as audit evidence.
- Future motif output must be able to cite `EdgeId`, `TransferRef`, `transfer_id`, `frame_index`, and `log_index` when present.
- If `origin_uncertain = true`, motif predicates that require exact call causality must refuse or downgrade.

## 6. TVFG Edge Requirements

TVFG edges must carry all motif-relevant evidence.

Current edge:

```rust
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: LaneId,
    pub asset_kind: AssetKind,
    pub edge_kind: EdgeKind,
    pub amount: U256,
    pub frame_index: usize,
    pub mint: bool,
    pub burn: bool,
    pub transfer_ref: TransferRef,
    pub chain_spec_tags: Vec<ChainSpecTag>,
    pub evm_storage_host: Address,
}
```

Required additions:

```rust
pub execution_index: u32,
pub log_index: Option<u32>,
pub trace_raw_index: Option<u32>,
pub origin_trace: Vec<u32>,
pub origin_uncertain: bool,
pub movement_source: MovementSource,
pub evidence: TransferEvidence,
pub registry_refs: Vec<RegistryEvidenceRef>,
```

Required invariants:

- `edge.id` is deterministic after sorting.
- `edge.transfer_ref` bijects to `EnrichedTransfer`.
- `edge.evidence.transfer_id` points back to canonical reconstruction evidence.
- Sorting remains deterministic by `execution_index`, then `frame_index`, then `transfer_ref`, then stable tie-breakers.
- Motifs never need to infer event order from `frame_index` alone.

## 7. Registry Architecture

The current `src/enrichment/registry.rs` is cosmetic. Build a new classification-grade registry.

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
  resolver.rs
```

### 7.1 Contract Registry

```rust
pub struct ContractEntry {
    pub chain_id: u64,
    pub address: Address,
    pub protocol: ProtocolId,
    pub version: Option<String>,
    pub role: ContractRole,
    pub valid_from_block: u64,
    pub valid_to_block: Option<u64>,
    pub confidence: RegistryConfidence,
    pub source: RegistrySource,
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

### 7.2 Event Registry

```rust
pub struct EventEntry {
    pub topic0: B256,
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    pub valid_contract_roles: Vec<ContractRole>,
    pub field_schema: EventFieldSchema,
}
```

Actions:

- `Swap`
- `AddLiquidity`
- `RemoveLiquidity`
- `Deposit`
- `Withdraw`
- `Borrow`
- `Repay`
- `Liquidate`
- `FlashLoan`
- `BridgeDeposit`
- `BridgeWithdraw`
- `OrderSettled`
- `Wrap`
- `Unwrap`
- `Fee`

### 7.3 Selector Registry

```rust
pub struct SelectorEntry {
    pub selector: [u8; 4],
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    pub valid_contract_roles: Vec<ContractRole>,
    pub arg_schema: Option<CallArgSchema>,
}
```

Selectors are supporting evidence unless calldata fully decodes and edge closure agrees.

### 7.4 Asset Relationship Registry

This is mandatory before position/liquidity/bridge motifs.

```rust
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
```

Relations:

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

### 7.5 Pool Registry

```rust
pub struct PoolEntry {
    pub chain_id: u64,
    pub pool: Address,
    pub protocol: ProtocolId,
    pub pool_type: PoolType,
    pub tokens: Vec<AssetId>,
    pub fee: Option<u32>,
    pub factory: Option<Address>,
    pub created_block: u64,
}
```

### 7.6 Router Registry

```rust
pub struct RouterEntry {
    pub chain_id: u64,
    pub router: Address,
    pub protocol: ProtocolId,
    pub version: Option<String>,
    pub known_selectors: Vec<[u8; 4]>,
    pub supported_actions: Vec<ProtocolAction>,
}
```

### 7.7 Bridge Registry

Only local bridge intent is provable without remote-chain data.

```rust
pub struct BridgeEntry {
    pub chain_id: u64,
    pub bridge: Address,
    pub protocol: ProtocolId,
    pub local_events: Vec<B256>,
    pub asset_map: Vec<(AssetId, AssetId)>,
}
```

Allowed future labels:

- `BridgeDepositLocal`
- `BridgeWithdrawLocal`

Do not emit complete cross-chain bridge finality without remote evidence.

### 7.8 AA Registry

No UserOp RPC. Use receipt logs only.

```rust
pub struct EntryPointEntry {
    pub chain_id: u64,
    pub address: Address,
    pub version: String,
    pub user_operation_event_topic: B256,
    pub sender_field: FieldLocation,
    pub paymaster_field: Option<FieldLocation>,
}
```

Correct output:

- `aa_sender` = smart account sender from receipt evidence.
- `operator` = bundler / tx signer.
- `paymaster` only when log/calldata evidence exposes it.
- smart-account owner/signer remains `Unverified`.

## 8. Registry Resolver

Build a resolver that annotates frames, logs, transfers, and TVFG edges.

```rust
pub struct RegistryEvidenceRef {
    pub id: RegistryEntryId,
    pub source: RegistrySourceKind,
    pub confidence: RegistryConfidence,
    pub matched_on: RegistryMatchKind,
}
```

Match kinds:

- `ContractAddress`
- `EventTopic`
- `FunctionSelector`
- `PoolComposition`
- `AssetRelation`
- `CodeHash`
- `FactoryDerived`

Rules:

- Registry evidence upgrades classification confidence.
- Registry evidence alone must not override graph closure.
- Missing registry evidence must not fail L3.
- Missing registry evidence must be represented as `RegistryCoverage::Missing`.

## 9. Attribution Context

Replace/extend current actor context with layered attribution.

```rust
pub struct AttributionContext {
    pub tx_signer: Address,
    pub tx_to: Option<Address>,
    pub account_sender: Option<Address>,
    pub operator: Option<Address>,
    pub gas_payer: Option<Address>,
    pub paymaster: Option<Address>,
    pub authority_subject: Option<Address>,
    pub authority_status: AuthorityStatus,
    pub beneficiary_candidates: Vec<Address>,
    pub unsupported_reasons: Vec<AttributionUnsupportedReason>,
}
```

Statuses:

- `TxSignerOnly`
- `SingleUserOperationSender`
- `MultipleUserOperationsUnsupported`
- `SmartAccountOwnerUnverified`
- `ForwarderUnverified`
- `Unknown`

Rules:

- `tx.from` is signer/operator, not always economic actor.
- ERC-4337 `sender` is smart-account actor, not owner.
- Multiple UserOps must not collapse into one actor.
- Motif detection may use `account_sender` as actor only within a supported scope.

## 10. L3 Quality Contract

Add:

```rust
pub struct L3Quality {
    pub ledger_basis: LedgerBasis,
    pub trace_quality: TraceQuality,
    pub registry_coverage: RegistryCoverage,
    pub attribution_status: AuthorityStatus,
    pub unsupported_reasons: Vec<L3UnsupportedReason>,
}
```

Values:

```rust
pub enum LedgerBasis {
    EventAndTraceOnly,
}
```

Do not include `StateDiffVerified`; it is out of architecture scope.

Quality flags:

- uncertain transfer origin exists
- calldata selector only
- missing registry evidence
- multi-UserOp unsupported
- self-transfers preserved separately
- protocol relation unknown
- known fee-on-transfer/rebasing asset from registry

## 11. Flow Scopes

Before motifs, L3 must define scope candidates.

```rust
pub struct FlowScope {
    pub id: ScopeId,
    pub kind: ScopeKind,
    pub edge_ids: BTreeSet<EdgeId>,
    pub frame_indices: BTreeSet<usize>,
    pub actor: Option<Address>,
    pub operator: Option<Address>,
    pub evidence_refs: Vec<EvidenceRef>,
    pub status: ScopeStatus,
}
```

Scope kinds:

- `WholeTransaction`
- `SingleUserOperation`
- `MultiUserOperationUnsupported`
- `RouterCall`
- `MulticallItem`
- `ProtocolEventGroup`
- `FlashLoanEnvelopeCandidate`
- `BridgeLocal`
- `Unknown`

Rules:

- Always emit `WholeTransaction`.
- Emit `SingleUserOperation` only when one UserOp is present or edge assignment is deterministic.
- Emit `MultiUserOperationUnsupported` when multiple UserOps exist and edges cannot be partitioned.
- Scope is not motif classification; it is a safe boundary proposal.

## 12. Completed L3 Artifact

The final L3 artifact should be:

```rust
pub struct L3Artifact {
    pub tx_hash: B256,
    pub chain_id: u64,
    pub attribution: AttributionContext,
    pub enriched_transfers: Vec<EnrichedTransfer>,
    pub registry_resolution: RegistryResolution,
    pub tvfg: TransactionValueFlow,
    pub scopes: Vec<FlowScope>,
    pub quality: L3Quality,
}
```

Motif detection starts only after this exists.

## 13. Required Invariants

### Ledger invariants

- Every economic TVFG edge maps to exactly one enriched transfer.
- Every enriched economic transfer maps to exactly one TVFG edge.
- Every edge maps back to canonical transfer evidence.
- Mint and burn sentinels are never raw zero address.
- Per-lane delta conservation holds over event/trace-derived ledger universe.
- Edge ordering is deterministic and based on execution evidence, not only frame preorder.

### Evidence invariants

- If `origin_uncertain = true`, it survives into TVFG edge and L3 quality.
- No future motif needs raw receipt/log lookup to cite basic evidence.
- Registry evidence is versioned and source-tagged.
- Cosmetic hints are never used as classification authority.

### Attribution invariants

- Exactly one graph-level transaction signer exists when tx exists.
- `tx_signer`, `operator`, `account_sender`, and `authority_subject` are separate fields.
- Multi-UserOp bundles never produce one collapsed actor.
- Smart-account sender is not claimed as owner/signer.

### Scope invariants

- Every edge belongs to at least `WholeTransaction`.
- Unsupported scopes are explicit.
- No scope claims segmentation if edge assignment is ambiguous.

## 14. What Should Be Correct Before Moving To Motifs

The following must be true:

1. A motif detector can identify every candidate edge and cite all evidence without raw RPC access.
2. A motif detector can know when edge causality is uncertain.
3. A motif detector can query registry evidence for protocol role, event, selector, asset relation, pool, router, bridge, and EntryPoint.
4. A motif detector can distinguish native wrapper, LP share, vault share, debt token, bridge token, and unknown token relation when registry data exists.
5. A motif detector can safely refuse multi-UserOp bundle attribution.
6. A motif detector can use deterministic scopes rather than inventing boundaries.
7. L3 output clearly states that ledger basis is event/trace-only, not state-diff verified.
8. L3 preserves enough residual information that unclassified edges cannot disappear.

## 15. Implementation Roadmap

### Phase 1: Evidence preservation

- Add `TransferEvidence`.
- Add evidence fields to `EnrichedTransfer`.
- Add evidence fields to TVFG `Edge`.
- Preserve ignored/self-transfer movements separately.
- Add tests proving evidence survives movement -> transfer -> enrichment -> TVFG.

### Phase 2: Registry foundation

- Add `src/registry`.
- Define contract/event/selector/asset/pool/router/bridge/AA registry schemas.
- Add in-memory/static loader first.
- Keep existing cosmetic hints separate.
- Add resolver output as `RegistryEvidenceRef`.

### Phase 3: Chain spec wiring

- Replace bare `ChainSpec::default()` in CLI with chain-aware registry-derived `ChainSpec`.
- Populate native wrapper data for supported chains.
- Add EntryPoint data via registry, not hardcoded only in classification.

### Phase 4: Attribution context

- Replace `TxContext` construction with `AttributionContext`.
- Derive TVFG `TxContext` from `AttributionContext` only as builder compatibility.
- Preserve multi-UserOp unsupported state in L3 artifact.

### Phase 5: L3 quality and scopes

- Add `L3Quality`.
- Add `FlowScope`.
- Generate `WholeTransaction`, AA scopes, router/protocol-event candidate scopes.
- Add deterministic scope tests.

### Phase 6: L3 artifact API

- Add `build_l3_artifact(...)`.
- CLI prints the artifact summary.
- Motif layer consumes `L3Artifact` only.

## 16. Stop Conditions

Do not start motif detection until:

- TVFG edges carry full evidence.
- Registry resolver exists and is versioned.
- Chain wrapper identity data is wired.
- Attribution context separates signer/operator/account sender/authority.
- L3 quality reports unsupported/missing evidence.
- Flow scopes exist.
- Golden tests cover current debug transactions and at least one synthetic case for each L3 invariant.

## 17. Correctness Boundary

With this architecture, L3 can be correct as:

> A complete, deterministic, event/trace-derived value-flow evidence graph with explicit registry resolution, attribution limits, scope candidates, and quality flags.

It cannot be correct as:

> A complete statement of actual token balance changes for nonstandard tokens.

It cannot prove:

- fee-on-transfer actual received amounts without balance diff
- rebasing balance effects without balance diff
- AA owner/signer behind smart account without account-specific evidence
- cross-chain bridge finality without remote-chain evidence
- off-chain MEV intent

Those must remain explicit uncertainty, not hidden assumptions.

