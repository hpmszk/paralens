# Paralens Engine State Report

**Crate version:** 0.1.0  
**Report date:** June 6, 2026  
**Scope:** Current architecture, capabilities, limitations, and operational state of the Paralens transaction analysis engine as implemented in this repository.

> This document is a **code-grounded snapshot** of the engine today. It supersedes older notes in `ENGINE_REPORT.md` where they diverge (e.g. removed `FeeRedirect` / `TaxExtraction` paths). For product vision and investor-facing narrative, see `Paralens Master Document.md`.

---

## Table of Contents

1. [Executive Summary](#1-executive-summary)
2. [What Paralens Does](#2-what-paralens-does)
3. [Architecture Overview](#3-architecture-overview)
4. [The Analysis Pipeline](#4-the-analysis-pipeline)
5. [Layer-by-Layer Reference](#5-layer-by-layer-reference)
6. [Supporting Systems](#6-supporting-systems)
7. [Entry Points & Tooling](#7-entry-points--tooling)
8. [Classification Philosophy](#8-classification-philosophy)
9. [Live Engine Examples](#9-live-engine-examples)
10. [Capabilities Matrix](#10-capabilities-matrix)
11. [Known Limitations & Gaps](#11-known-limitations--gaps)
12. [Future Possibilities](#12-future-possibilities)
13. [Test Coverage](#13-test-coverage)
14. [Environment & Operations](#14-environment--operations)
15. [Key Files Reference](#15-key-files-reference)
16. [Glossary](#16-glossary)

---

## 1. Executive Summary

Paralens is a **deterministic, layer-structured transaction analysis engine** for EVM chains. Given a transaction hash, it:

1. Reconstructs canonical value movements from execution traces
2. Builds a structural model of flows (scopes, primitives, motifs)
3. Composes a single top-level **intent label** via an ordered grammar
4. Optionally prices inventory deltas in USD at a block-pinned snapshot

The engine is **mechanism-first, not strategy-first**. It proves *what structurally occurred* (swaps, cycles, wraps, liquidations, bridges) before composing intent. It does **not** infer off-chain MEV strategy, portfolio rebalancing intent, or cross-transaction profit unless structural evidence supports it.

### Maturity Snapshot

| Area | Status | Notes |
|------|--------|-------|
| **L0 Reconstruction** | Production-quality | Geth `callTracer` + `withLog`; persistent cache |
| **L1 Evidence** | Stable | Movements + frames + logs; optional `prestateTracer` diff |
| **L2 TVFG** | Stable | Lane conservation invariants; relay collapse |
| **L3 Structure** | Strong | Scopes, 9 primitive kinds, route synthesis, actor ranking |
| **L4 Meaning** | Strong | 11 structural detectors + semantic registry upgrades |
| **L5 Composition** | Mature v1 | ~45 ordered grammar rules; single projected intent |
| **L6 Economic** | Transaction-local | Inventory deltas, gas, partial USD; no realized PnL |
| **Registry** | Ethereum mainnet | Curated YAML; structural classification works without it |
| **Wallet tooling** | Functional | `fetch_wallet` batch classifier + TUI |
| **Multi-tx accounting** | Contract only | `position_accounting/` exists but is unwired |

### Design Invariants

- Each layer consumes **immutable artifacts** from prior layers
- L4+ never mutates L3; L5 never reinterprets L4 — it only composes claims
- Every claim is **typed, cited, and refusable**; silent misclassification is avoided by design
- Orchestration lives in one place: `src/analysis.rs::analyze_transaction`

---

## 2. What Paralens Does

### Inputs

| Input | Required | Source |
|-------|----------|--------|
| Transaction hash | Yes | CLI / API caller |
| Execution trace | Yes | Geth `debug_traceTransaction` (Chainnodes) |
| Receipt + logs | Yes | Same RPC provider |
| Registry snapshot | No (defaults on Ethereum) | `src/registry/ethereum_v1.yaml` |
| Price snapshot | No | Live RPC via `economic_valuation.rs` |
| Balance diff | No | `prestateTracer` with `diffMode: true` |

### Outputs (`TransactionAnalysis`)

| Field | Layer | Description |
|-------|-------|-------------|
| `reconstruction` | L0 | Movements, gas, outcome, V4 currency map |
| `attribution` | L0 | Execution frames, attributed logs |
| `evidence` | L1 | Normalized evidence artifact |
| `tvfg` | L2 | Token-Value Flow Graph |
| `l3` | L3 | Scope tree + structural primitives |
| `l4` | L4 | Motifs, semantic scopes, edge coverage |
| `intent_composition` | L5 | Fragments + projected intent |
| `intents` | L5 | v1-compatible single-intent vec |
| `price_snapshot` | L6 prep | Block-pinned USD prices (optional) |
| `economic` | L6 | `TransactionEconomicOutcome` |

### What Paralens Is Not (Today)

- Multi-transaction portfolio / wallet PnL engine
- Price oracle (prices are pinned snapshots, not live feeds)
- Balance history reconstructor across time
- Smart contract decompiler
- Off-chain MEV intent reader
- System that requires registry entries to classify structural patterns

---

## 3. Architecture Overview

```
                         ┌─────────────────────────────────────┐
                         │         External Services           │
                         │  Chainnodes (debug_trace)           │
                         │  HyperSync (wallet index)           │
                         │  ETH_RPC_URL (USD pricing)          │
                         └──────────────┬──────────────────────┘
                                        │
Transaction hash ──────────────────────▼
┌──────────────────────────────────────────────────────────────────┐
│ L0  reconstruction/                                              │
│     fetch tx + trace → movements, gas, attribution, V4 currencies │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L1  l1_evidence/                                                 │
│     Evidence: movements, frames, logs, non-value events          │
│     optional BalanceDiff from prestateTracer                     │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L2  l2_ledger/                                                   │
│     TVFG: nodes (addresses), lanes (assets), edges (transfers)   │
│     collapse_relay_nodes() demotes pure pass-through addresses   │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L3  l3_structure/                                                │
│     Scope tree + structural primitives + route synthesis         │
│     Actor candidate ranking (signer-first, non-zero-delta bias)  │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L4  l4_meaning/                                                  │
│     11 structural detectors → motifs                             │
│     semantic.rs: registry upgrades (Structural → Protocol)       │
│     subordinate_instrumental_wraps(): wrap/unwrap as mechanism   │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L5  l5_composition/                                              │
│     Ordered grammar (~45 rules) → IntentComposition              │
│     projected_intent: single v1 label for CLI/TUI                │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────────┐
│ L6  l6_economic/                                                 │
│     Inventory deltas, position deltas, structural profit, gas    │
│     Optional USD via pinned PriceSnapshot                        │
│     Explicit refusal: realized/unrealized PnL                    │
└────────────────────────────┬─────────────────────────────────────┘
                             ▼
                    TransactionAnalysis
                  (src/analysis.rs)
```

### Module Map (`src/`)

| Module | Role |
|--------|------|
| `reconstruction/` | L0: trace ingestion, movement extraction, attribution, gas |
| `l1_evidence/` | L1: evidence normalization |
| `l2_ledger/` | L2: TVFG builder |
| `l3_structure/` | L3: scopes, primitives, route synthesis, economics helpers |
| `l4_meaning/` | L4: detectors, motifs, semantic annotations |
| `l5_composition/` | L5: grammar rules, intent composition |
| `l6_economic/` | L6: transaction economic outcome |
| `analysis.rs` | L0→L6 orchestration boundary |
| `economic_valuation.rs` | CLI-side USD price snapshot construction |
| `enrichment/` | Protocol hints on transfers (AA, WETH, bytecode fingerprints) |
| `registry/` | YAML registry loader, resolver, discovery cache |
| `datastore/` | Persistent RPC + HyperSync cache (`.paralens_data/`) |
| `wallet_query/` | HyperSync query builders for wallet index |
| `presentation/` | Display models for CLI/TUI (`WalletClassifyRowV2`) |
| `position_accounting/` | **Future** multi-tx accounting contracts (unwired) |
| `profile/` | Cosmetic tag reader for enrichment hints |

---

## 4. The Analysis Pipeline

`analyze_transaction` in `src/analysis.rs` is the single orchestration entry point.

### Step-by-step

```
1. process_transaction_full(provider, tx_hash)
   └─ fetch tx + trace → reconstruct_movements → canonicalize → split economic

2. V4 swap synthesis (if not reverted and v4_currencies non-empty)
   └─ decode_v4_swap_events + synthesize_v4_movements
   └─ V4 internal settlement does not emit per-leg ERC-20 Transfers

3. Evidence::from_parts(tx, movements, attribution)
   └─ attach optional balance_diff from prestateTracer

4. build_tvfg(&evidence) + collapse_relay_nodes()

5. build_l3_structure(&evidence, &tvfg)
   └─ scope tree, primitives, route synthesis, actor ranking

6. build_l4_meaning_from_evidence(evidence, tvfg, l3, registry, options)
   └─ structural detectors + semantic upgrades + instrumental wrap subordination

7. compose_intent_composition(l4, l3.attribution, evidence, classifier_version)
   └─ ordered grammar → IntentComposition with projected_intent

8. build_usd_price_snapshot (optional, via ETH_RPC_URL)
   └─ Chainlink ETH/USD + Uniswap V2/V3 pool pricing for ERC-20s

9. EconomicOutcomeBuilder::build(tvfg, l3, l4, intents)
   └─ inventory deltas, position deltas, structural profit, priced deltas, refusals

10. debug_assert_invariants() — tracing::warn on violation (never panics in release)
```

### Runtime Invariants (diagnostic)

The pipeline checks (via `tracing::warn!`, not panic in release):

1. **TVFG lane conservation** — net delta per lane across non-mint/burn nodes = 0
2. **Actor election** — elected actor has non-zero net delta when economic movements exist
3. **Motif edge uniqueness** — no edge claimed by multiple non-mechanism motifs
4. **Rule exhaustiveness** — economic movements + `UnknownComplexFlow` triggers warning

---

## 5. Layer-by-Layer Reference

### 5.1 L0 — Reconstruction

**Module:** `src/reconstruction/`

Fetches raw transaction data and produces deterministic canonical transfers.

| Submodule | Purpose |
|-----------|---------|
| `ingestion/chainnodes.rs` | `ChainProvider` impl: tx, trace, prestate diff |
| `trace_rpc/geth.rs` | Geth JSON-RPC client, env URL resolution |
| `trace_rpc/synthesize.rs` | Flatten call tree to depth-first trace list |
| `attribution/` | Frame tree, log attribution, reconciliation |
| `movements/` | ERC-20/721/1155/native extraction, canonicalization |
| `movements/v4.rs` | Uniswap V4 Swap event → synthetic movements |
| `gas_accounting.rs` | EIP-1559 gas breakdown |
| `cache/` | In-memory reconstruction cache |

**Key types:** `ReconstructionOutput`, `Movement`, `Movements`, `GasAccounting`, `ExecutionOutcome`

**Movement sources:** trace value transfers, log-based ERC events, synthetic V4 swaps

**Chain support:** `ChainId` enum — Ethereum, Base, Arbitrum, Optimism, Polygon, Other(u64). Registry defaults to empty outside Ethereum mainnet.

---

### 5.2 L1 — Evidence

**Module:** `src/l1_evidence/`

Normalizes L0 output into a stable evidence artifact for all downstream layers.

```rust
pub struct Evidence {
    pub tx: EvidenceTx,           // hash, from, to, chain_id, block_number
    pub movements: Movements,     // economic + non_economic
    pub frames: Vec<ExecutionFrame>,
    pub logs: Vec<AttributedLog>,
    pub non_value_events: Vec<OpaqueNonValueEvent>,
    pub balance_diff: Option<BalanceDiff>,  // prestateTracer ground truth
}
```

**Balance diff:** Native ETH only today. ERC-20 storage diffs deferred. Attached when `paralens` CLI successfully calls `fetch_prestate_diff`.

---

### 5.3 L2 — TVFG (Token-Value Flow Graph)

**Module:** `src/l2_ledger/`

The geometric substrate for all structural reasoning.

| Concept | Definition |
|---------|------------|
| **Node** | Address (EOA or contract) with per-lane `I256` delta |
| **Lane** | `LaneId` (B256) — native ETH or per-token asset lane |
| **Edge** | Directed transfer with amount, mint/burn flags, full provenance |
| **Mint/Burn** | Virtual `MINT_SOURCE` / `BURN_SINK` nodes for token creation/destruction |

**Post-processing:** `collapse_relay_nodes()` demotes addresses with zero net delta (hooks, relays, pass-through contracts) so they do not win actor election.

**Invariants:** Lane conservation, execution ordering, origin certainty markers on edges.

---

### 5.4 L3 — Structure

**Module:** `src/l3_structure/`

Partitions the TVFG into nested scopes and detects structural shapes.

#### Scope Tree

- Built from TVFG edge connectivity
- Leaf scopes drive L4 detector inputs
- `ClosedValueSystem` scopes link to covering primitives

#### Structural Primitives (`StructuralPrimitiveKind`)

| Primitive | Meaning |
|-----------|---------|
| `LinearFlow` | Single-direction transfer path |
| `ExchangeLeg` | Two-party swap within one scope |
| `MultiHopRoute` | Connected chain of ≥3 swap edges |
| `TransactionRoute` | Actor-neutral multi-hop route (synthesized) |
| `ClosedCycle` | Closed value loop without same-lane profit proof |
| `ProfitableClosedCycle` | Same-lane profit on closed cycle |
| `RoundTripEnvelope` | Borrow/repay structural envelope |
| `AmbiguousClosedSystem` | Closed system needing decomposition |
| `Residual` | Unclassified traced edges |

#### Route Synthesis (`route_synthesis.rs`)

- Builds `TransactionRoute` from ambiguous swap blobs
- Merges orphan `ExchangeLeg` primitives when same actor
- Cross-scope `AmbiguousClosedSystem` merge with convergence fingerprint (recent fix)

#### Actor Attribution

- `AttributionContext`: tx signer, authority subject, smart-account status
- Actor candidate ranking: signer-first heuristic + **non-zero net delta** requirement
- Prevents V4 hooks / relay addresses from winning actor election

#### Quality Metrics

- `structural_coverage_numerator/denominator` — edge coverage by scopes
- `origin_uncertainty_present` — any edge with uncertain origin
- `unsupported_reasons` — AA, bridge, forwarder gaps

---

### 5.5 L4 — Meaning

**Module:** `src/l4_meaning/`

#### Structural Detectors (evaluation order)

| # | Detector | Input Primitive / Condition |
|---|----------|----------------------------|
| 1 | `TransactionRevertedDetector` | Reverted tx |
| 2 | `CyclicArbitrageDetector` | `ProfitableClosedCycle` |
| 3 | `CyclicExchangeDetector` | `ClosedCycle` |
| 4 | `TransactionRouteDetector` | `TransactionRoute` / route primitives |
| 5 | `StructuralRoundTripDetector` | `RoundTripEnvelope` |
| 6 | `StructuralSplitExchangeDetector` | Split exchange shape |
| 7 | `StructuralMultiHopExchangeDetector` | `MultiHopRoute` |
| 8 | `StructuralExchangeDetector` | `ExchangeLeg` |
| 9 | `ClosedValueFlowDetector` | `AmbiguousClosedSystem` |
| 10 | `IdentityWrapDetector` | WETH deposit / wrap patterns |
| 11 | `LinearTransferDetector` | `LinearFlow` / single edges |

#### Motif Kinds (selected)

**Structural:** `LinearTransfer`, `StructuralExchange`, `StructuralMultiHopExchange`, `StructuralSplitExchange`, `CyclicExchange`, `CyclicArbitrage`, `ClosedValueFlow`, `StructuralRoundTrip`, `IdentityWrap`, `IdentityUnwrap`, `CrossPoolPriceConvergence`

**Protocol-proven (registry):** `ProtocolSwap`, `ProtocolMultiHopExchange`, `LiquidityAdd`, `LiquidityRemove`, `LendingDeposit`, `LendingWithdraw`, `Borrow`, `Repay`, `Liquidate`, `BridgeDepositLocal`, `BridgeWithdrawLocal`, `NftSale`, `FlashLoan`, `LoanRefinanced`, etc.

**Approvals:** `ApprovalGrant`, `ApprovalRevoke`, `ApprovalForAllGrant`, `Permit`

#### Motif Status

| Status | Meaning |
|--------|---------|
| `StructurallyClosed` | Proven by invariants alone (no registry required) |
| `Proven` | Registry/protocol evidence cited |
| `Candidate` | Weak / diagnostic |
| `Refused` | Detector could not close with typed reason |

#### Semantic Layer (`semantic.rs`)

- Registry-backed upgrades: e.g. `StructuralExchange` → `ProtocolSwap`
- Semantic scopes: lending, LP, bridge, NFT, approvals
- Additional semantic motifs appended after structural pass

#### Mechanism Subordination

`subordinate_instrumental_wraps()` marks `IdentityWrap`/`IdentityUnwrap` as `mechanism = true` when their edges overlap exchange-family motifs. These remain in the audit trail but are excluded from L5 primary/secondary composition.

#### Quality Metrics

- `structural_motifs_without_registry` — structurally closed but not registry-proven
- `edge_coverage` — per-scope deterministic edge claims

---

### 5.6 L5 — Intent Composition

**Module:** `src/l5_composition/`

#### Architecture (revised v2)

```
l5_composition/
├── intent.rs      — Intent, IntentKind, IntentComposition, IntentFragment
├── ctx.rs         — GrammarCtx + MotifQuery DSL
├── classify.rs    — MotifKind → bool predicates
├── rule.rs        — GrammarRule trait, RuleSet, MatchResult
├── grammar.rs     — Legacy rule implementations
├── registry.rs    — default_rule_set() — sole source of rule ordering
├── graph.rs       — compose_intent_composition()
└── rules/
    ├── control.rs   — reverted, multi-user-unsupported
    ├── transfer.rs  — simple/batch transfer, wrap/unwrap
    ├── defi.rs      — lending, liquidity, bridge, leveraged
    ├── bridge.rs    — bridge-specific rules
    ├── nft.rs       — NFT sale/purchase
    └── utility.rs   — catch-all utilities
```

#### Grammar Model

- ~45 rules in **fixed priority order**; first match wins
- Each rule is a `GrammarRule` impl with `name()`, `version()`, `try_match()`
- `explain_rules()` returns per-rule match diagnostics for debugging

#### Output Shape

```rust
pub struct IntentComposition {
    pub fragments: Vec<IntentFragment>,   // v2 multi-fragment (preserved)
    pub projected_intent: Intent,         // v1 single label (what CLI shows)
    pub provenance: IntentProvenance,
}
```

Current pipeline emits **one projected intent** per transaction.

#### Intent Taxonomy (`IntentKind`)

| Category | Labels |
|----------|--------|
| Movement | `SimpleTransfer`, `BatchTransfer`, `NonEconomic`, `ContractDeployment` |
| Wrap | `NativeWrapOnly`, `NativeUnwrapOnly` |
| Trading | `Swap`, `AggregatedSwap`, `StructuralExchangeOnly`, `CyclicExchange` |
| DeFi | `LiquidityProvision`, `LiquidityRemoval`, `LendingDeposit`, `LendingWithdraw`, `Borrow`, `Repay`, `Liquidation` |
| Combined | `LeveragedPositionOpen`, `LeveragedPositionClose`, `LiquidationArbitrage` |
| Arbitrage | `Arbitrage`, `AtomicArbitrage`, `FlashFundedArbitrage` |
| Approvals | `ApprovalOnly`, `ApprovalAndAction` |
| Bridge | `BridgeOutLocal`, `BridgeInLocal`, `BridgeDeposit` |
| NFT | `NftPurchase`, `NftSale`, `NftTransfer` |
| Other | `LoanRefinanced`, `Batch`, `UnknownComplexFlow`, `TransactionReverted` |

#### Intent Status → Confidence

| Status | Typical Confidence |
|--------|-------------------|
| `Proven` | High — all primary motifs registry-proven |
| `PartiallyProven` | Medium — mix of structural + unproven |
| `Refused` | — required motif refused |
| `Unsupported` | — grammar inapplicable (e.g. multi-user-op) |
| `UnknownComplex` | — no rule matched |

#### Arbitrage Gate

Requires `CyclicArbitrage` and/or `CrossPoolPriceConvergence` + route evidence. Parallel disconnected exchange legs → `AggregatedSwap`, not `Arbitrage`.

---

### 5.7 L6 — Economic Outcome

**Module:** `src/l6_economic/`

**Scope:** Single transaction only.

#### Produces

| Output | Description |
|--------|-------------|
| `inventory_deltas` | Per-subject, per-lane signed quantity changes |
| `priced_deltas` | USD-valued deltas when price snapshot available |
| `position_deltas` | Debt/collateral/LP position effect hooks |
| `structural_profit` | Same-lane cycle profit (token-native, not accounting PnL) |
| `costs` | Gas (and extensible: flash fees, protocol fees) |
| `refusals` | Typed reasons for unsupported claims |

#### Explicitly Refuses

```
realized_pnl   → unsupported_requires_multi_transaction_state
unrealized_pnl → unsupported_requires_multi_transaction_state
```

These belong to `position_accounting/` (future downstream engine).

#### Valuation Modes (CLI display)

| Label | Condition |
|-------|-----------|
| `token_delta_only` | No price RPC / snapshot failed |
| `partial_usd_snapshot` | Some assets priced, some refused |
| `full_usd_snapshot` | All inventory deltas priced |

#### Gas Attribution

- Transaction gas cost always computed
- Actor gas attribution depends on `EconomicPolicy` — CLI shows `actor_gas_attribution=not_charged_to_actor` when actor is not the gas payer

---

## 6. Supporting Systems

### 6.1 Registry

**File:** `src/registry/ethereum_v1.yaml` (~1600 lines)

| Entry Type | Approx. Count |
|------------|---------------|
| Contracts | ~57 (100 `protocol:` refs incl. nested) |
| Events | 38 |
| Selectors | 41 |

**Policy:**
- Registry **enriches** motifs; never required for structural classification
- Pools inferred structurally from trace flows, not enumerated per-pool
- Loaded automatically for `--chain ethereum`; empty registry for other chains
- `--empty-registry` flag bypasses YAML for structural-only testing

**Loader:** `load_registry_from_yaml` → `RegistryResolverImpl` with blake3 snapshot ID

### 6.2 Enrichment

**Module:** `src/enrichment/`

Adds protocol hints to individual transfers (used in tests and future display):

- Static address registry lookup
- Bytecode fingerprint similarity
- Event signature registry (topic0)
- Chain-spec tags: WETH wrap/unwrap, EntryPoint handleOps, Multicall

Enrichment does **not** mutate movement amounts. L1 log amounts are sealed truth.

### 6.3 Economic Valuation

**Module:** `src/economic_valuation.rs` (~1077 lines)

CLI-side live price fetch → pinned `PriceSnapshot` for L6.

**Pricing sources (Ethereum mainnet):**
- Chainlink ETH/USD feed at historical block
- Uniswap V2 `getReserves` for token/quote pairs
- Uniswap V3 TWAP (`observe`) across fee tiers
- Quote tokens: USDC, USDT, WETH

**Limitations:**
- Ethereum mainnet only for live USD
- Long-tail / illiquid tokens often unpriced
- Monolithic module — candidate for split

### 6.4 Datastore

**Module:** `src/datastore/`

Persistent on-disk cache at `.paralens_data/` (override: `PARALENS_DATA_DIR`).

```
.paralens_data/
  meta.json
  chainnodes/{chain}/{endpoint}/rpc/{request_id}.json
  chainnodes/{chain}/{endpoint}/trace/{tx_hash}.json
  hypersync/{chain}/wallet_index/{query_id}/chunks/*.json
  hypersync/{chain}/wallet_index/{query_id}/result.json
```

Enables offline replay, CI fixtures, and fast wallet re-classification.

### 6.5 Position Accounting (Future)

**Module:** `src/position_accounting/`

Contract-only module for downstream multi-tx engine:

- Inventory lots, debt lots
- Replay cursor, reorg handling
- Realized / unrealized PnL valuation
- **Not wired** into `analyze_transaction` or any binary today

---

## 7. Entry Points & Tooling

### 7.1 `paralens` — Single Transaction CLI

```bash
cargo run --bin paralens -- [--empty-registry] [--chain <chain>] <tx_hash>
```

**Chains:** `ethereum`/`1`, `base`/`8453`, `arbitrum`/`42161`, `optimism`/`10`, `polygon`/`137`, or numeric ID.

**Output sections:** L0 Reconstruction → L1 Evidence → L2 TVFG → L3 Structure → L4 Meaning → L5 Intent → L6 Economic (clean USD display).

**Environment:**

| Variable | Purpose |
|----------|---------|
| `TRACE_RPC_URL` or `CHAINNODES_API_KEY` | Geth debug trace RPC |
| `ETH_RPC_URL` | USD pricing (defaults to trace URL) |
| `HYPERSYNC_URL` | Datastore HyperSync endpoint |
| `PARALENS_DATA_DIR` | Cache root |

### 7.2 `fetch_wallet` — Wallet Batch Classifier

```bash
cargo run --bin fetch_wallet -- <address> [--limit N] [--refresh]
```

- Fetches wallet tx index via HyperSync (cached)
- Classifies each tx through `analyze_transaction`
- TUI table: `#, tx_hash, intent, fee, received, pnl, motifs`
- Aggregates intent histogram on completion

**Requires:** `ENVIO_API_TOKEN` + Chainnodes credentials

### 7.3 `query` Binary

Lightweight HyperSync query utility (`src/bin/query.rs`).

### 7.4 Presentation Layer

**Module:** `src/presentation/economic.rs`

Maps `TransactionAnalysis` → `WalletClassifyRowV2` with `DisplayMoney`, `ValuationState`, `TxWarning`.

**Important:** Wallet "PnL" column = `actor_after_gas_quote_value` (transaction-local USD net), **not** realized trading profit.

---

## 8. Classification Philosophy

### What the engine answers

> "What structurally happened in this transaction, and what is the best-supported canonical label?"

### What it does not answer (today)

> "Was this profitable MEV?" / "Is the bot rebalancing inventory?" / "What is the operator's long-term strategy?"

### Decision hierarchy

```
Structural evidence (L3/L4)  →  always available, registry-independent
Registry evidence (L4 semantic)  →  upgrades Structural → Protocol, enables Proven status
Grammar composition (L5)  →  first matching rule, mechanism motifs subordinated
Economic facts (L6)  →  transaction-local only, refuses multi-tx claims
```

### Why `AggregatedSwap` dominates bot transactions

Multi-pool MEV/searcher transactions typically produce:
- Many independent `ExchangeLeg` primitives (one per pool scope)
- `StructuralExchange` motifs without closed A→…→A cycle
- No `CyclicArbitrage` or `CrossPoolPriceConvergence`

The grammar correctly labels these `AggregatedSwap` (PartiallyProven) rather than inventing an `Arbitrage` or `PortfolioRebalance` label without structural proof.

---

## 9. Live Engine Examples

From `docs/v4/dbg/2.txt` (June 2026 runs):

### Example A — WETH wrap + multi-hop swap

**Tx:** `0x88e7…e623`

| Layer | Result |
|-------|--------|
| L0 | 13 economic movements, 123 frames, 701k gas |
| L2 | 9 edges, 5 nodes |
| L3 | 7 primitives: ExchangeLeg, LinearFlow, RoundTripEnvelope, Residual, TransactionRoute |
| L4 | 6 motifs: IdentityUnwrap, LinearTransfer, StructuralRoundTrip, IdentityWrap, StructuralMultiHopExchange |
| L5 | **AggregatedSwap** (PartiallyProven, Medium) |
| L6 | +0.00023807 WETH / −0.00023807 ETH ≈ $0.00 net; gas $0.32 not charged to actor |

### Example B — 13-pool MEV-style transaction

**Tx:** `0x48f1…2cf18`

| Layer | Result |
|-------|--------|
| L0 | 61 movements, 150 frames, 1.3M gas |
| L2 | 49 edges, 20 nodes |
| L3 | 21 primitives: 14 ExchangeLegs, MultiHopRoute, TransactionRoute, AmbiguousClosedSystem |
| L4 | 24 motifs: 13× StructuralExchange, StructuralMultiHopExchange, ClosedValueFlow, IdentityUnwrap×3 |
| L5 | **AggregatedSwap** (PartiallyProven) — primary motifs [3, 5] |
| L6 | +0.11 ETH ($176); long-tail token unpriced; 35/42 deltas priced; 3 unpriced assets |

### Example C — Cross-asset swap with unpriced token

**Tx:** `0x1a9c…c9d6`

| Layer | Result |
|-------|--------|
| L3 | AmbiguousClosedSystem, TransactionRoute, ExchangeLeg |
| L4 | ClosedValueFlow, StructuralMultiHopExchange, StructuralExchange |
| L5 | **AggregatedSwap** (PartiallyProven) |
| L6 | +WETH $66; input ERC-20 unpriced; partial snapshot 8/10 |

---

## 10. Capabilities Matrix

| Capability | Supported | Quality | Notes |
|------------|-----------|---------|-------|
| Native ETH transfers | ✅ | High | |
| ERC-20/721/1155 transfers | ✅ | High | Log + trace based |
| Uniswap V4 swap synthesis | ✅ | Medium | Synthetic movements from Swap events |
| WETH wrap/unwrap | ✅ | High | IdentityWrap/Unwrap motifs |
| Single-hop swap detection | ✅ | High | StructuralExchange |
| Multi-hop route detection | ✅ | High | TransactionRoute, StructuralMultiHopExchange |
| Cyclic arbitrage detection | ✅ | High | Requires same-lane profit proof |
| Flash loan envelopes | ✅ | Medium | Registry-proven when matched |
| Lending/LP/bridge/NFT (registry) | ✅ | Medium | Requires registry entry |
| Smart account / AA batches | ⚠️ | Low | Often Batch/UnknownComplexFlow |
| Cross-chain bridge (full) | ⚠️ | Low | Local motifs only; remote evidence needed |
| Fee-on-transfer / tax tokens | ⚠️ | Low | Structural heuristics only |
| USD valuation | ⚠️ | Partial | Mainnet; liquid tokens well-priced |
| Realized wallet PnL | ❌ | — | position_accounting unwired |
| Multi-chain registry | ❌ | — | Ethereum YAML only |

---

## 11. Known Limitations & Gaps

### 11.1 Classification

| Gap | Impact |
|-----|--------|
| No `PortfolioRebalance` / `MEV` intent | Multi-leg bots → `AggregatedSwap` |
| No parallel swap bundle primitive | N parallel swaps stay as N ExchangeLegs |
| `AmbiguousClosedSystem` decomposition incomplete | Some txs fall to `UnknownComplexFlow` (see `Issues.md` P0) |
| Registry pool coverage | Most swaps `StructurallyClosed`, not `Proven` |
| AA / multi-user operations | `Batch` or unsupported |
| Exotic DEXes (Crypto.com, etc.) | Structural only |

### 11.2 Economics

| Gap | Impact |
|-----|--------|
| No realized/unrealized PnL | Wallet "PnL" is tx-local net |
| Single-tx scope | Cannot value inventory from prior txs |
| Partial price snapshots | Long-tail tokens unpriced |
| Gas not always attributed to actor | Depends on payer vs elected actor |

### 11.3 Engineering

| Gap | Impact |
|-----|--------|
| `economic_valuation.rs` monolith | Hard to test/maintain in isolation |
| `position_accounting/` unwired | No replay engine |
| L5 v2 fragments underused in display | Single projected intent shown |
| Classification latency ~2–3s/tx | Trace RPC bound |
| `prestateTracer` optional | ERC-20 balance validation not yet wired |

### 11.4 Infrastructure (from `.env.example` — planned, not all wired)

The `.env.example` references future infrastructure (PostgreSQL, Kafka, Redis, ClickHouse, Elasticsearch, Axum API) that is **not implemented** in the current Rust crate. Today the engine runs as CLI binaries with local file cache.

---

## 12. Future Possibilities

### Near-term (engine quality)

1. **AmbiguousClosedSystem fallback** — decompose to LinearTransfer motifs (Issues.md P0)
2. **Cross-asset closed-system decomposition** — better ClosedValueFlow handling
3. **Registry expansion** — V4 hooks, FoT tokens, more DEX routers
4. **Live golden fixtures** — cache known txs in `.paralens_data/`, CI regression
5. **Parallel swap bundle primitive** — structural grouping before L4

### Medium-term (economics & UX)

1. Split `economic_valuation.rs` into snapshot / pricing / subject modules
2. Honest wallet display — rename "PnL" to "tx net (USD)"
3. TUI detail panel — actor, block, `explain_rules`, valuation refusals
4. Wire `position_accounting/` — wallet replay → realized PnL
5. ERC-20 `prestateTracer` diff interpretation

### Long-term (product)

1. Multi-chain registry snapshots
2. L5 multi-fragment display in UI
3. MEV builder payment / coinbase transfer detection
4. API server (Axum) + evidence store (Elasticsearch)
5. Streaming wallet analysis (Kafka backbone)

---

## 13. Test Coverage

| Suite | Path | Focus |
|-------|------|-------|
| `reconstruction` | `tests/reconstruction/` | Pipeline, attribution, cache, canonical invariants |
| `enrichment` | `tests/enrichment/` | AA, FoT, ERC777, diamond, determinism, compile-fail UI |
| `l2_tvfg` | `tests/l2_tvfg/` | Nodes, lanes, edges |
| `l3_scope` | `tests/l3_scope/` | Scope tree structure |
| `l3_primitives` | `tests/l3_primitives/` | Routes, cycles, flash, triangular arb, V3 callback |
| `l4_motif` | `tests/l4_motif/` | Per-detector, exchange, arbitrage, reverted |
| `golden` | `tests/golden/` | L5 intent acceptance (kinds + actor) |
| `registry` | `tests/registry/` | Loader, resolver, validation, conflicts |
| `l5_composition` | `tests/l5_composition.rs` | Grammar rule unit tests |
| `compile_fail` | `tests/compile_fail.rs` | API stability guards |

**Gaps:** End-to-end live HyperSync txs in CI, wallet-level economic aggregation, exotic DEX protocols.

---

## 14. Environment & Operations

### Required for single-tx analysis

```bash
# .env
TRACE_RPC_URL=https://mainnet.chainnodes.org/<API_KEY>
# or
CHAINNODES_API_KEY=<API_KEY>

ETH_RPC_URL=https://eth-mainnet.g.alchemy.com/v2/<KEY>  # optional, for USD
```

### Required for wallet classification

```bash
ENVIO_API_TOKEN=<token>
CHAINNODES_API_KEY=<key>
HYPERSYNC_URL=https://eth-traces.hypersync.xyz  # optional
```

### Cache management

```bash
# Default cache location
ls .paralens_data/

# Force refresh
cargo run --bin fetch_wallet -- --refresh <address>
```

### Performance

| Operation | Typical Latency |
|-----------|----------------|
| Cached tx (trace on disk) | <100ms |
| Cold tx (RPC fetch) | 2–3s |
| Wallet 1000 txs (cold) | ~30–50 min |
| Wallet 1000 txs (cached) | ~2–5 min |

---

## 15. Key Files Reference

| Path | Role |
|------|------|
| `src/lib.rs` | Public crate surface |
| `src/analysis.rs` | **L0→L6 orchestration** |
| `src/reconstruction/mod.rs` | L0 entry: `process_transaction_full` |
| `src/reconstruction/trace_rpc/geth.rs` | Geth RPC + prestateTracer |
| `src/reconstruction/movements/v4.rs` | Uniswap V4 synthesis |
| `src/l1_evidence/mod.rs` | Evidence types |
| `src/l2_ledger/builder.rs` | TVFG construction |
| `src/l2_ledger/tvfg.rs` | TVFG types |
| `src/l3_structure/lib.rs` | `build_l3_structure` |
| `src/l3_structure/primitives.rs` | Primitive detection (1954 lines) |
| `src/l3_structure/route_synthesis.rs` | Route synthesis |
| `src/l4_meaning/mod.rs` | Detector orchestration |
| `src/l4_meaning/motif.rs` | Motif types |
| `src/l4_meaning/detectors/` | Individual detectors |
| `src/l5_composition/registry.rs` | Rule ordering |
| `src/l5_composition/grammar.rs` | Rule implementations |
| `src/l6_economic/builder.rs` | Economic outcome builder |
| `src/economic_valuation.rs` | USD price snapshots |
| `src/registry/ethereum_v1.yaml` | Protocol registry |
| `src/presentation/economic.rs` | Display models |
| `src/datastore/mod.rs` | Persistent cache |
| `src/bin/paralens.rs` | Single-tx CLI |
| `src/bin/fetch_wallet.rs` | Wallet classifier + TUI |
| `src/position_accounting/` | Future accounting (unwired) |

---

## 16. Glossary

| Term | Definition |
|------|------------|
| **TVFG** | Token-Value Flow Graph — directed graph of value transfers with per-address lane deltas |
| **Lane** | Asset identifier within TVFG (native ETH or specific ERC-20) |
| **Scope** | Partition of TVFG edges representing a coherent sub-flow |
| **Primitive** | L3 structural shape (ExchangeLeg, ClosedCycle, etc.) |
| **Motif** | L4 labeled claim over a scope with proof status and evidence citations |
| **Intent** | L5 top-level transaction classification (Swap, Arbitrage, etc.) |
| **Mechanism** | Protocol plumbing (wrap, flash envelope) subordinated from intent composition |
| **StructurallyClosed** | Motif proven by invariants without registry |
| **Proven** | Motif backed by registry/protocol evidence |
| **PartiallyProven** | Intent with mix of structural and unproven primary motifs |
| **Pinned snapshot** | Content-addressed price set at a specific block — deterministic repricing |
| **Projected intent** | v1-compatible single label derived from L5 IntentComposition |

---

*Generated from source inspection of Paralens v0.1.0, June 6 2026. Update when layers, rules, or registry coverage change materially.*
