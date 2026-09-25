# The Transaction Engine (L0 → L6)

> **What actually happened in this transaction?**
> The engine turns a tx hash into a deterministic, economically-honest analysis:
> normalized value movements, a token-value-flow graph, structural primitives,
> semantic motifs, one transaction-level intent, and transaction-local economics.

- **Crate:** `paralens-core` (`crates/core/`), published under the lib name `paralens`.
- **Entry point:** `analyze_transaction()` in [`crates/core/src/analysis.rs`](../crates/core/src/analysis.rs).
- **Output:** `TransactionAnalysis`, projected for consumers into `TxReport`
  ([`crates/core/src/presentation/tx_report.rs`](../crates/core/src/presentation/tx_report.rs)).
- **HTTP surface:** `POST /analyze` — see [`http-api.md`](http-api.md).

## 0. Design principles

1. **One RPC seam.** Only L0 touches the network, via the `ChainProvider` trait.
   L1–L6 are **pure functions** of L0's output (+ optional prestate diff and
   price snapshot). This is what makes the entire suite offline-testable.
2. **Layer purity.** Each layer consumes prior artifacts read-only and emits a
   new one. L5 never mutates L4; L6 never reclassifies. No layer reaches
   backward.
3. **The registry enriches, never gates.** Every structural classification is
   derivable with an *empty* registry. The registry *upgrades* structural motifs
   into named protocol claims when evidence matches (e.g. `StructuralExchange` →
   `ProtocolSwap`; a Morpho `Supply` log → `LendingDeposit`).
4. **Determinism.** Given the same L0 bytes, the analysis is bit-stable.
   Content-addressed movement/registry IDs make artifacts hashable and cacheable.
5. **THE RULE.** Every classification fix lands a `crates/core/tests/corpus/`
   fixture in the same change (see [`../CONTRIBUTING.md`](../CONTRIBUTING.md) and §8).

## 1. The pipeline at a glance

`analyze_transaction<P: ChainProvider>(provider, tx_hash, options) -> TransactionAnalysis`

```
L0  Reconstruction   trace + tx + receipt ──► normalized economic Movements
        │                                     (+ V4 synthetic movements)
L1  Evidence         canonical bundle: tx, movements, frames, logs, balance_diff
        │
L2  Ledger           TVFG: nodes (addresses), edges (movements), per-lane deltas
        │            + collapse transparent relay/router nodes
L3  Structure        scopes + structural primitives (exchange legs, cycles,
        │            routes) + actor/beneficiary election
L4  Meaning          Motifs (structural detectors → registry semantic upgrade)
        │
L5  Composition      ordered grammar of motifs ──► one IntentKind
        │
L6  Economic         inventory/position deltas, structural profit, costs,
                     optional USD valuation & atomic realized PnL
```

| Layer | Module | Produces | Largest file |
|-------|--------|----------|--------------|
| L0 | [`crates/core/src/reconstruction/`](../crates/core/src/reconstruction/) | `ReconstructionOutput`, `AttributedTransaction` | — |
| L1 | [`crates/core/src/l1_evidence/`](../crates/core/src/l1_evidence/) | `Evidence` | — |
| L2 | [`crates/core/src/l2_ledger/`](../crates/core/src/l2_ledger/) | `TVFG` | `builder.rs` (~510) |
| L3 | [`crates/core/src/l3_structure/`](../crates/core/src/l3_structure/) | `L3Structure` | `primitives.rs` (~1,932) |
| L4 | [`crates/core/src/l4_meaning/`](../crates/core/src/l4_meaning/) | `L4Meaning` | `semantic.rs` (~1,124) |
| L5 | [`crates/core/src/l5_composition/`](../crates/core/src/l5_composition/) | `IntentComposition` | `grammar.rs` (~1,382) |
| L6 | [`crates/core/src/l6_economic/`](../crates/core/src/l6_economic/) | `TransactionEconomicOutcome` | `builder.rs` (~509) |
| Registry | [`crates/core/src/registry/`](../crates/core/src/registry/) | `RegistrySnapshot` / resolver | `ethereum_v1.yaml` (~1,968) |
| Pricing | [`crates/core/src/economic_valuation.rs`](../crates/core/src/economic_valuation.rs) | `PriceSnapshot` | ~1,885 |
| Present | [`crates/core/src/presentation/tx_report.rs`](../crates/core/src/presentation/tx_report.rs) | `TxReport` | ~907 |

## 2. Entry point — `crates/core/src/analysis.rs`

```rust
pub async fn analyze_transaction<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
    options: AnalyzeOptions<'_>,
) -> anyhow::Result<TransactionAnalysis>
```

### `AnalyzeOptions<'a>`

| Field | Type | Purpose |
|-------|------|---------|
| `chain_id` | `ChainId` | Which chain (Ethereum today). |
| `registry` | `&RegistryResolverImpl` | Protocol semantics; may be empty. |
| `classifier_version` | `u32` | Stamped into outputs for reproducibility. |
| `price_rpc_url` | `Option<&str>` | If set, L6 builds a USD `PriceSnapshot`. |
| `balance_diff` | `Option<BalanceDiff>` | `prestateTracer` native-ETH ground truth. |
| `on_stage` | `Option<&dyn Fn(&'static str)>` | Progress callback (`"L2 build TVFG"` …). |

### `TransactionAnalysis` (the full result)

| Field | Type | Layer |
|-------|------|-------|
| `reconstruction` | `ReconstructionOutput` | L0 |
| `attribution` | `AttributedTransaction` | L0 |
| `evidence` | `Evidence` | L1 |
| `tvfg` | `TVFG` | L2 |
| `l3` | `L3Structure` | L3 |
| `l4` | `L4Meaning` | L4 |
| `intent_composition` | `IntentComposition` | L5 |
| `intents` | `Vec<Intent>` | L5 (projected) |
| `price_snapshot` | `Option<PriceSnapshot>` | L6 |
| `price_warning` | `Option<String>` | L6 |
| `economic` | `TransactionEconomicOutcome` | L6 |
| `behavioral` | `BehavioralSignals` | cross-cut |

`BehavioralSignals` carries non-value exploit/MEV hints: `flagged_actor`,
`flagged_counterparty`, `top_level_selector`, `contracts_created`,
`distinct_venues_touched`, `received_only`.

**Orchestration order** (exact): L0 `process_transaction_full` → (if V4 pools
resolved) synthesize V4 movements + dedupe → L1 `Evidence::from_parts` → L2
`build_tvfg` → `collapse_relay_nodes` → L3 `build_l3_structure_with_registry` →
L4 `build_l4_meaning_from_evidence` → extract `BehavioralSignals` → L5
`compose_intent_composition` → (if `price_rpc_url`) `build_usd_price_snapshot` →
L6 `EconomicOutcomeBuilder.build` → `append_balance_diff_refusals` →
`debug_assert_invariants` (warns via `tracing`, never panics in release).

## 3. L0 — Reconstruction

**Responsibility:** tx hash → deterministic, complete economic **movements** +
an attributed execution tree. Reverted txs (`status != 1`) produce **no**
movements. This is the only layer that performs I/O.

### The RPC seam — `ChainProvider`

[`crates/core/src/reconstruction/ingestion/mod.rs`](../crates/core/src/reconstruction/ingestion/mod.rs):

```rust
#[async_trait]
pub trait ChainProvider: Send + Sync {
    fn chain_id(&self) -> ChainId;
    fn provider_id(&self) -> ProviderId;
    async fn fetch_transaction(&self, tx_hash: B256) -> Result<RawTransaction, ReconstructionError>;
    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError>;
    async fn fetch_prestate_diff(&self, tx_hash: B256) -> Result<Option<BalanceDiff>, _> { Ok(None) }
}
```

| Provider | File | Use |
|----------|------|-----|
| `ChainnodesProvider` | `ingestion/chainnodes.rs` | Geth JSON-RPC (`debug_traceTransaction`, `callTracer` + `withLog`); optional `DataStore` cache. Used by `paralens`, `server`. |
| `HyperSyncProvider` | `ingestion/hypersync.rs` | Bulk Envio HyperSync (tx + traces + logs), rebuilds the call tree via `build_call_tree`. Used by `fetch_wallet`, protocol aggregation. |
| `FixtureProvider` | `ingestion/fixture.rs` | Offline `tx.json` + `trace.json`. **Powers the entire corpus with zero RPC.** |

`ChainId`: `Ethereum | Base | Arbitrum | Optimism | Polygon | Other(u64)`.

### Boundary types — `boundary.rs`

- **`RawTransaction`**: `hash`, `block_number`, `tx_index`, `from`, `to`,
  `value`, `gas_used`, `effective_gas_price`, `base_fee`, `miner`, `status`,
  `logs: Vec<RawLog>`, `traces: Vec<RawTrace>`.
- **`RawLog`**: `address`, `topics`, `data`, `log_index`.
- **`RawTrace`**: frame identity, value, `trace_address`, call/reward/selfdestruct metadata.

### The critical correctness idea: movements, not Transfer logs

The single most common reason PnL/analytics tools are quietly wrong is
reconstructing balances from ERC-20 `Transfer` events alone. That misses:

- **Native ETH** — plain sends and *internal* ETH moved by contracts only appear
  in traces.
- **WETH deposit/withdraw** — wrap/unwrap emit their own events, not `Transfer`.
- **Uniswap V4 internal accounting** — swaps settle inside the singleton
  PoolManager and are reconstructed from `Swap` events into synthetic movements.
- **Fee-on-transfer / rebasing** — the log value ≠ what actually landed.

L0 reads the **trace**, so the movement set is complete. Modules
(`crates/core/src/reconstruction/movements/`):

| File | Role |
|------|------|
| `types.rs` | `AssetId`, `Movement`, `Movements`, `MovementOrigin/Source`, `reconstruct_movements()` — merges tx value, trace native, ERC-20/721/1155 logs, WETH deposit/withdraw, selfdestruct. |
| `canonicalize.rs` | `canonicalize_movements()` — dedup + stable sort. |
| `timeline.rs` | dense `execution_index` after merging trace + log order. |
| `v4.rs` | `synthesize_v4_movements()`, `decode_v4_swap_events()` — Uniswap V4 synthetics. |
| `mod.rs` | `split_economic_movements()` — routes self-transfer / zero-amount to `non_economic`. |

- **`AssetId`**: `NativeEth | Erc20(Address) | Nft(Address,U256) | Erc1155(Address,U256)`.
- **`NonEconomicReason`**: `SelfTransfer | ZeroAmount | V4SettlementDuplicate`.

### Attribution — `crates/core/src/reconstruction/attribution/`

`attribute_from_call_tree_with_context()` folds `callTracer`+`withLog` into
`ExecutionFrame`s and `AttributedLog`s, reconciles attributed logs to the
receipt, and validates. Output `AttributedTransaction`: `tx_hash`, `provider_id`,
`frames`, `attributed_logs`, `attributed_transfers`, `data_quality`.

### Gas — `gas_accounting.rs`

`GasAccounting` (`gas_used`, `base_fee`, `priority_fee_per_gas`,
`proposer_reward`, `burned_base_fee`) is **metadata**, not a TVFG edge; it
becomes an L6 cost line. Gas is a real, recurring PnL drag (including on failed
txs) and must never be dropped.

### Public API — `mod.rs`

```rust
pub struct ReconstructionOutput {
    pub outcome: ExecutionOutcome,      // Success{gas_used} | Reverted{gas_used}
    pub gas: GasAccounting,
    pub movements: Movements,
    pub block_number: u64,
    pub v4_currencies: BTreeMap<B256, V4PoolCurrencies>,
}
pub async fn process_transaction_full<P: ChainProvider>(...)
    -> Result<(ReconstructionOutput, AttributedTransaction), ReconstructionError>;
```

## 4. L1 — Evidence

[`crates/core/src/l1_evidence/mod.rs`](../crates/core/src/l1_evidence/mod.rs). An **immutable canonical
bundle** that binds movements, execution frames, and logs so every upper layer
reads the same ground truth.

```rust
pub struct Evidence {
    pub tx: EvidenceTx,                          // hash, from, to, chain_id, block_number
    pub movements: Movements,
    pub frames: Vec<ExecutionFrame>,
    pub logs: Vec<AttributedLog>,
    pub non_value_events: Vec<OpaqueNonValueEvent>,   // logs not consumed by movements
    pub balance_diff: Option<BalanceDiff>,            // prestate native-ETH truth
}
```

`EvidenceRef` is the citation type used across layers:
`Movement(id) | Edge(u32) | Log(idx) | Frame(idx)`. `Evidence::from_parts` builds
the `non_value_events` from logs no economic movement consumed.

## 5. L2 — Ledger (TVFG)

[`crates/core/src/l2_ledger/`](../crates/core/src/l2_ledger/). The **Token-Value-Flow Graph**: nodes are
addresses, edges are movements, and every node carries a per-**lane** signed
delta. A *lane* (`LaneId = B256`) is a chain-scoped asset identity
(`asset_lane_id(chain_id, asset)`), so ETH-on-Ethereum and each ERC-20 are
distinct conserved lanes.

```rust
pub struct TVFG {
    pub nodes: BTreeMap<NodeId, Node>,     // Node.delta: BTreeMap<LaneId, I256>
    pub edges: Vec<Edge>,                  // Edge { from, to, asset, amount, mint, burn, provenance }
    pub by_address: BTreeMap<Address, NodeId>,
    pub by_movement: BTreeMap<u64, EdgeId>,
    pub mint_source: NodeId,               // synthetic source for mints
    pub burn_sink: NodeId,                 // synthetic sink for burns
    pub total_minted / total_burned: BTreeMap<LaneId, U256>,
    pub builder_version: u32,
}
pub fn build_tvfg(evidence: &Evidence) -> Result<TVFG, LedgerBuildError>;
pub fn collapse_relay_nodes(tvfg, tx_signer, tx_to, protect_tx_to);
```

- **`AssetKind`**: `Native | Erc20 | Erc721 | Erc1155`.
- **`EdgeProvenance`**: full lineage (movement_id, source, frame/log/trace indices,
  caller, emitter, sighash, origin uncertainty) so any edge is auditable.
- **`collapse_relay_nodes`** removes transparent pass-through nodes (e.g. routers
  that net to zero) so that pool legs close into recognizable exchanges.
  `protect_tx_to=false` when `tx.to` is registered infrastructure.

Lane conservation (mint/burn accounted via the synthetic source/sink) is a
global invariant checked post-pipeline.

## 6. L3 — Structure

[`crates/core/src/l3_structure/`](../crates/core/src/l3_structure/). Partitions the TVFG into **scopes**,
detects **structural primitives** (exchange legs, cycles, routes), and elects the
**economic actor** — all *without* needing the registry.

```rust
pub struct L3Structure {
    pub attribution: AttributionContext,
    pub scopes: ScopeTree,
    pub primitives: Vec<StructuralPrimitive>,
    pub non_value_events: Vec<OpaqueNonValueEvent>,
    pub quality: L3StructuralQuality,
}
pub fn build_l3_structure_with_registry(evidence, tvfg, resolver) -> L3Structure;
```

### Actor election — `attribution.rs`

The **actor ≠ signer** distinction is central to smart-money analytics. MEV bots,
smart accounts (ERC-4337), and forwarders mean the address that *benefits* is
often not the address that *signed*. `AttributionContext` tracks `tx_signer`,
`tx_to`, `gas_payer`, `account_sender`, `operator`, `paymaster`,
`authority_subject`/`authority_status`, `beneficiary_candidates`, and the elected
`operating_subject`. `AuthorityStatus` covers `TxSignerOnly`,
`SingleUserOperationSender`, `MultipleUserOperationsUnsupported`,
`SmartAccountOwnerUnverified`, `ForwarderUnverified`.

### Scopes — `scope_tree.rs` (~977 lines)

`ScopeKind`: `WholeTransaction | FrameSubtree{root} | OrderedComponent{first,last}
| ClosedValueSystem{primitive}`. `ScopeStatus`: `Established | Candidate |
Refused{reason}`. Scopes localize detection so a multicall or router batch is
partitioned into independently classifiable components.

### Primitives — `primitives.rs` (~1,932 lines, the largest engine file)

`StructuralPrimitiveKind`: `LinearFlow | ExchangeLeg | MultiHopRoute |
TransactionRoute | ClosedCycle | ProfitableClosedCycle | RoundTripEnvelope |
AmbiguousClosedSystem | Residual`.

Each primitive carries `StructuralInvariant`s it satisfies (`EdgeClosed`,
`LaneClosed`, `OrderedByExecutionIndex`, `NoMintOrBurn`,
`UniqueProfitBeneficiary`, `SameLaneProfit`, `IntermediateLaneNeutrality`,
`NoUnclaimedParticipantEdges`, `OriginCertain`) and, when it can't be proven, a
typed `RefusalReason` (35 variants). **This is the honesty mechanism:** the
engine refuses rather than guesses, and the refusal reason tells you exactly what
is missing.

`route_synthesis.rs` merges ambiguous swap blobs and cross-scope actor routes;
`economics.rs` computes `EconomicLeg`/`EconomicSheet` and the multi-venue
price-convergence signal that L4/L5 use to distinguish real arbitrage.

## 7. L4 — Meaning (Motifs)

[`crates/core/src/l4_meaning/`](../crates/core/src/l4_meaning/). Turns structural primitives into
**motifs**: first via registry-independent structural detectors, then via a
**semantic upgrade** pass that uses the registry to promote structural motifs into
named protocol claims.

```rust
pub struct L4Meaning {
    pub annotations: SemanticAnnotations,
    pub semantic_scopes: BTreeMap<ScopeId, Vec<SemanticScope>>,
    pub motifs: Vec<Motif>,
    pub edge_coverage: BTreeMap<ScopeId, EdgeCoverage>,
    pub quality: L4Quality,
}
```

Build order: run structural detectors → `build_semantic_annotations` →
`apply_semantic_upgrades` (Structural\* → Protocol\*) → `build_semantic_scopes` →
`semantic_motifs` (registry-native motifs) → `subordinate_instrumental_wraps`.

### `MotifKind` — the full L4 vocabulary

`LinearTransfer`, `StructuralExchange`, `ProtocolSwap`, `StructuralSplitExchange`,
`ProtocolSplitSwap`, `StructuralMultiHopExchange`, `ProtocolMultiHopExchange`,
`CrossPoolPriceConvergence`, `CyclicExchange`, `ClosedValueFlow`,
`CyclicArbitrage`, `IdentityWrap`, `IdentityUnwrap`, `StructuralRoundTrip`,
`FlashLoan`, `LoanRefinanced`, `LiquidityAdd`, `LiquidityRemove`,
`LiquidationArbitrage`, **`LendingDeposit`**, **`LendingWithdraw`**, **`Borrow`**,
**`Repay`**, **`Liquidate`** *(the five that carry Morpho)*, `BridgeDepositLocal`,
`BridgeWithdrawLocal`, `NftSale`, `NftPaymentCandidate`, `ApprovalGrant`,
`ApprovalRevoke`, `ApprovalForAllGrant`, `Permit`, `DexLimitOrderPlacement`,
`TransactionReverted`.

`MotifStatus`: `StructurallyClosed | Proven | Candidate | Refused`.

### Structural detectors — `detectors/`

Priority-ordered over leaf scopes; each enforces per-scope edge-coverage
invariants via the `Detector` trait (`applicable` / `detect`).

| Detector | Emits |
|----------|-------|
| `TransactionRevertedDetector` | `TransactionReverted` |
| `CyclicArbitrageDetector` | `CyclicArbitrage` (profitable same-lane cycle) |
| `CyclicExchangeDetector` | `CyclicExchange` (cycle, profit unproven) |
| `TransactionRouteDetector` | `StructuralMultiHopExchange` / `CrossPoolPriceConvergence` |
| `StructuralRoundTripDetector` | `StructuralRoundTrip`, → `FlashLoan` via registry |
| `StructuralSplitExchangeDetector` | `StructuralSplitExchange` |
| `StructuralMultiHopExchangeDetector` | `StructuralMultiHopExchange` |
| `StructuralExchangeDetector` | `StructuralExchange` |
| `ClosedValueFlowDetector` | `ClosedValueFlow` |
| `IdentityWrapDetector` | `IdentityWrap` / `IdentityUnwrap` |
| `LinearTransferDetector` | `LinearTransfer` |

### Semantic layer — `semantic.rs` (~1,124 lines)

`SemanticAnnotations` indexes registry evidence by contract / event log / frame /
asset / edge. It upgrades motifs (`StructuralExchange` → `ProtocolSwap`) and mints
registry-native motifs directly from events — including **the Morpho lending
motifs**: a `Supply`/`SupplyCollateral` log (`EventSemantic::Deposit`) →
`LendingDeposit`; `Borrow` → `Borrow`; `Repay` → `Repay`;
`Withdraw`/`WithdrawCollateral` → `LendingWithdraw`; `Liquidate` → `Liquidate`.

## 8. L5 — Composition (Intent)

[`crates/core/src/l5_composition/`](../crates/core/src/l5_composition/). A **deterministic ordered
grammar** collapses the L4 motif set into exactly one transaction-level
`IntentKind` (plus optional fragments). `GRAMMAR_VERSION = 1`.

```rust
pub fn compose_intent_composition(...) -> IntentComposition;
// IntentComposition { id, fragments, projected_intent, provenance }
```

The rule set (`registry.rs::default_rule_set()`, ~50+ rules) runs in fixed
priority: control (reverted / unsupported multi-userop) → dex limit order → NFT
acquisition → transfers → swaps → MEV/arbitrage → DeFi singles → fallbacks →
`non_economic`. Rules are grouped into modules `rules/{control,bridge,defi,nft,
transfer,utility}.rs`.

### `IntentKind` — the full L5 vocabulary

- **Movement/control:** `BridgeDeposit`, `NonEconomic`, `ContractDeployment`,
  `ContractInteraction`, `SimpleTransfer`, `BatchTransfer`, `NativeWrapOnly`,
  `NativeUnwrapOnly`.
- **Trading:** `Swap`, `AggregatedSwap`, `StructuralExchangeOnly`,
  `CyclicExchange`, `DexLimitOrderPlacement`.
- **DeFi positions:** `LiquidityProvision`, `LiquidityRemoval`, **`LendingDeposit`**,
  **`LendingWithdraw`**, **`Borrow`**, **`Repay`**, **`Liquidation`**.
- **Combined:** `LeveragedPositionOpen`, `LeveragedPositionClose`,
  `LiquidationArbitrage`, `Arbitrage`, `AtomicArbitrage`, `FlashFundedArbitrage`,
  `MevBundle`, `TreasurySweep`.
- **Approvals:** `ApprovalOnly`, `ApprovalAndAction`.
- **Bridge:** `BridgeOutLocal`, `BridgeInLocal`.
- **NFT:** `NftPurchase`, `NftSale`, `NftTransfer`.
- **Other:** `LoanRefinanced`, `Batch`, `UnknownComplexFlow`, `TransactionReverted`.

`IntentStatus`: `Proven | PartiallyProven | Refused | Unsupported | UnknownComplex`.

**The five Morpho intents** (`LendingDeposit`, `LendingWithdraw`, `Borrow`,
`Repay`, `Liquidation`) are what the protocol layer aggregates. The engine already
composes them today given the Morpho registry entries (see §10).

## 9. L6 — Economic

[`crates/core/src/l6_economic/`](../crates/core/src/l6_economic/). **Output-only, transaction-local**
economics. It does *not* compute multi-tx PnL (that's the wallet layer) — except
atomic realized PnL for a self-contained profitable cycle (arbitrage).

```rust
pub struct TransactionEconomicOutcome {
    pub kind: TransactionOutcomeKind,   // ValueAndPositionDeltas | GasOnly | NonEconomic
    pub subject: Option<Address>,
    pub inventory_deltas: Vec<InventoryDelta>,     // per-address lane deltas
    pub position_deltas: Vec<PositionDelta>,       // DeFi/NFT/bridge position effects
    pub structural_profit: Vec<StructuralProfit>,  // token-native surplus from cycles
    pub costs: Vec<EconomicCost>,                  // Gas | FlashLoanFee | ProposerPayment | ProtocolFee
    pub priced_deltas: Vec<PricedDelta>,           // USD, if PriceSnapshot present
    pub realized_pnl: Vec<RealizedPnl>,            // AtomicClosedCycle basis only
    pub refusals: Vec<EconomicRefusal>,            // typed "can't prove this here"
    pub policy: EconomicPolicy,
    ...
}
```

Built by `EconomicOutcomeBuilder` from `(tvfg, structure, meaning, intents)` plus
an optional `PriceSnapshot`. It refuses cleanly when it needs multi-tx state
(`EconomicRefusalReason::{UnrealizedPnlRequiresMultiTransactionState, ...}`) —
those refusals are what the wallet layer resolves.

### Pricing — `economic_valuation.rs` (~1,885 lines)

`build_usd_price_snapshot(rpc_url, chain_id, block, evidence, registry)` builds a
block-pinned `PriceSnapshot` from Chainlink feeds, registry asset relations
(wstETH→stETH→ETH, ERC-4626 `convertToAssets`, stable pegs), and DEX pool
reserves — the tiered, recursive pricing model described in
[`wallet-intelligence.md`](wallet-intelligence.md) §Pricing. Realized swap
prices are truth (the trade *is* the exchange rate); external marks are only for
valuing open holdings. Mainnet-only today.

## 10. The Registry — how protocols become "known"

[`crates/core/src/registry/`](../crates/core/src/registry/). An immutable, content-addressed snapshot of
protocol semantics loaded from [`ethereum_v1.yaml`](../crates/core/src/registry/ethereum_v1.yaml)
(embedded at compile time). **It never gates classification — it upgrades it.**

Sections: `contracts`, `events`, `selectors`, `capabilities`, `asset_relations`,
`factories`, `bridges`, `aa_entrypoints`, `fingerprints`.

- **`ContractEntry`**: `{chain_id, address, protocol, version, role, valid_from_block, ...}`.
  `ContractRole` includes `LendingPool`, `Vault`, `Router`, `Pool`, `Factory`, …
- **`EventEntry`**: `{topic0, signature, protocol, action, semantic, schema, valid_emitter_roles}`.
  `EventSemantic` includes `Deposit`, `Withdraw`, `Borrow`, `Repay`, `Liquidation`,
  `Swap`, `FlashLoan`, `AddLiquidity`, …
- **`SelectorEntry`**: `{selector, signature, protocol, action, semantic, valid_target_roles}`.
- **`AssetRelation`** / `AssetRelationKind`: `NativeWrapper`, **`Erc4626Share`**,
  `LpShare{pool}`, `DebtToken`, `CollateralReceipt`, `RebasingToken`,
  `FeeOnTransferToken`, `KnownStableUsd`, … — how receipt/share tokens resolve to
  underlying value for pricing and reconciliation.

Separate from protocol semantics: `flagged.rs` (`FlaggedCategory::ExploitDrainer`
— curated attacker EOAs) and `infra.rs` (`InfraRole::BlockBuilder` — MEV builder
coinbases). These drive reputational attribution and the smart-money exclusion
lists.

### Morpho in the registry — current state

Morpho Blue is **already modeled** in `ethereum_v1.yaml`:

- **Contract:** `0xBBBBBbbBBb9cC5e90e3b3Af64bdAF62C37EEFFCb`,
  `protocol: morpho_blue`, `role: LendingPool`, `valid_from_block: 18883124`.
- **7 events** with real `topic0`s and field schemas: `Supply`→Deposit,
  `SupplyCollateral`→Deposit, `Withdraw`→Withdraw, `WithdrawCollateral`→Withdraw,
  `Borrow`→Borrow, `Repay`→Repay, `Liquidate`→Liquidation. Every event's
  `topic1` is the `bytes32` `marketId`; the schemas map `onBehalf`/`receiver`/
  `borrower`/`liquidator` from indexed topics.
- **8 selectors:** supply / withdraw / borrow / repay / supplyCollateral /
  withdrawCollateral / liquidate / flashLoan, all targeting `LendingPool`.

**Consequence:** the engine already classifies a direct Morpho Blue supply/borrow/
liquidate correctly at L4/L5. Known registry gaps — MetaMorpho vault contracts,
`Erc4626Share` relations, `morpho_blue` capabilities, and a
`contracts_by_protocol` resolver — are open work; extending
`ethereum_v1.yaml` is the preferred fix over special-casing addresses in the
pipeline.

### Typed protocol projections — why the registry alone is not enough

Classification and *quantification* are separate problems, and the registry only
solves the first. A lending motif is proven from its protocol event, which
usually lands in a scope of its own, while the value moves in sibling
`LinearTransfer` motifs elsewhere. `attach_quantities` sums TVFG edges on motifs
in the delta's **own** scope, so in that common case it has nothing to add —
measured across the corpus it contributes on **1 of 10** lending deltas
(`lending/aave_v3_borrow`, where the borrow motif happens to carry its edges).

So L6 runs typed passes after it, one per protocol, each deriving the quantity
from what that protocol's events actually state:

| Module | Source of the quantity | Venue |
|---|---|---|
| [`morpho.rs`](../crates/core/src/morpho.rs) → `attach_morpho_quantities` | Morpho's events name a market but **no token**, so each decoded action is paired against the TVFG edge that realized it; a tie refuses rather than guesses | market id (`topic1`) |
| [`aave.rs`](../crates/core/src/aave.rs) → `attach_aave_quantities` | Aave's events name both reserve and amount, so the quantity is read from the event directly | the **emitting pool** — mainnet runs Core, Prime, EtherFi and Horizon, and they must not share a balance |

Reading Aave's amount from the event rather than from an edge is not just
simpler: an ETH supply routed through the WETH gateway produces ETH, WETH *and*
aToken edges, and choosing among them would be a guess.

Both passes fill only empty quantities, so neither overwrites the generic path,
but **the venue is assigned independently of the quantity** — only a typed pass
can know the venue, and `aave_v3_borrow` is the fixture that proved it: the
generic path filled its quantity, the typed pass then skipped the delta
entirely, and the debt arrived venue-less.

Adding a protocol means a decoder module, a pass, and a field on
`ProtocolActions` — not another `build_with_*` method.

## 11. Output projection — `TxReport`

[`crates/core/src/presentation/tx_report.rs`](../crates/core/src/presentation/tx_report.rs).
`TX_REPORT_SCHEMA_VERSION = 2`. `tx_report(analysis, chain_id, registry)` is a
**pure projection** — no engine work, no extra RPC — into the consumer DTO:
`schema_version`, `chain`, `tx`, `execution`, `classification`, `economics`,
`steps` (ordered motif timeline), and drill-downs (`inventory_deltas`,
`position_effects`, `motifs`, `attribution`, `pipeline_stats`). This is what
`POST /analyze` returns and what the wallet/protocol layers consume per tx.
`economic.rs` provides display helpers (`economic_subject`,
`tx_economic_summary`, `wallet_classify_row`).

## 12. Invariants & the corpus

Global invariants (G1–G10) are enforced structurally on **every** fixture by
[`tests/corpus/invariants.rs`](../crates/core/tests/corpus/invariants.rs) (currently G1, G4,
G5, G6, G8, G10; tighten toward G2/G3/G7/G9 — never loosen). Examples: TVFG lane
conservation, actor-delta consistency, motif-edge uniqueness, rule
exhaustiveness.

The corpus is a **hermetic regression suite** served offline by `FixtureProvider`:

```
tests/corpus/<category>/<id>/
    tx.json        RawTransaction        (L0 input, committed)
    trace.json     NormalizedCallFrame   (L0 input, committed)
    expected.json  targeted assertions   (intent_kind, primary_motifs, flags, notes)
```

**Workflow to add/fix a transaction** (see [`../CONTRIBUTING.md`](../CONTRIBUTING.md)
for the authoritative steps): run it → diagnose → fix in the right layer → mint the
fixture (`paralens --dump-fixture`) → trim `expected.json` + add a manifest row →
`cargo test --test corpus` green for the new fixture *and every prior one*.

```bash
cargo test --test corpus -- --nocapture       # hermetic, no RPC, no env
cargo test                                     # full layer-organized suite
cargo run --bin paralens -- <tx_hash>          # analyze one tx (diagnostic)
cargo run --bin paralens -- --dump-fixture <dir> <tx_hash>
```

## 13. Extending the engine (checklist)

1. **New protocol event/selector** → add `EventEntry`/`SelectorEntry` to
   `ethereum_v1.yaml` with the correct `semantic` and `valid_*_roles`. No code
   change if it maps to an existing `EventSemantic`/`SelectorSemantic`.
2. **New structural pattern** (no protocol) → add a `Detector` in
   `l4_meaning/detectors/` and a `MotifKind`.
3. **New transaction-level meaning** → add an `IntentKind` + a grammar rule in
   `l5_composition/rules/` (register in `registry.rs::default_rule_set()` at the
   right priority).
4. **New receipt/share token valuation** → add an `AssetRelation` (e.g.
   `Erc4626Share`) so pricing/reconciliation can resolve underlying value.
5. **Always** land a corpus fixture in the same change. A fix isn't done until
   the full corpus is green.
