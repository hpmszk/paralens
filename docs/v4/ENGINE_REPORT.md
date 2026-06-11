# Paralens Engine Report

**Version:** 0.1.0 (crate)  
**Last updated:** June 2026  
**Scope:** Architecture, current capabilities, known gaps, and operational state of the Paralens transaction analysis engine.

---

## 1. Executive Summary

Paralens is a **deterministic, layer-structured transaction analysis engine** for Ethereum. Given a transaction hash, it reconstructs token flows from traces, builds a structural model of what happened, classifies the transaction into a canonical intent label, and optionally prices inventory deltas in USD.

The engine is **mechanism-first, not strategy-first**. It proves *what structurally occurred* (swaps, cycles, wraps, tax redirects, liquidations) before composing a single top-level intent. It deliberately does **not** infer MEV strategy, portfolio intent, or cross-transaction profit unless structural evidence supports it.

**Maturity snapshot:**

| Area | Status |
|------|--------|
| L0 trace reconstruction | Production-quality; cached via HyperSync + Chainnodes |
| L1–L3 structural analysis | Strong for swaps, cycles, routes, wraps |
| L4 motif detection | 12 structural detectors + semantic upgrades |
| L5 intent grammar | ~40 ordered rules; single projected intent per tx |
| L6 economic outcome | Transaction-local only; no realized/unrealized PnL |
| Registry | Curated Ethereum mainnet YAML (~57 contracts, 38 events, 41 selectors) |
| Wallet tooling | `fetch_wallet` TUI over HyperSync index + batch classification |
| Multi-tx accounting | Contract only (`position_accounting/`); not wired |

---

## 2. Architecture Overview

```
Transaction hash
       │
       ▼
┌──────────────────────────────────────────────────────────────┐
│ L0  Reconstruction (reconstruction/)                         │
│     RPC/trace fetch → canonical movements, gas, frames        │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L1  Evidence (l1_evidence/)                                  │
│     Movements + attribution + logs → Evidence artifact         │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L2  TVFG (l2_ledger/)                                        │
│     Token-Value Flow Graph: nodes, lanes, edges              │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L3  Structure (l3_structure/)                                │
│     Scope tree + structural primitives                       │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L4  Meaning (l4_meaning/)                                    │
│     Detectors → motifs; semantic registry upgrades           │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L5  Composition (l5_composition/)                            │
│     Ordered grammar → IntentKind + fragments                 │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
┌──────────────────────────────────────────────────────────────┐
│ L6  Economic (l6_economic/)                                   │
│     Inventory deltas, gas costs, optional USD snapshot       │
└────────────────────────────┬─────────────────────────────────┘
                             ▼
                    TransactionAnalysis
              (analysis.rs — shared orchestration)
```

**Orchestration boundary:** `src/analysis.rs::analyze_transaction` is the single pipeline entry point for L0→L6. Binaries (`paralens`, `fetch_wallet`) should call this and keep CLI/display logic separate.

**Design invariant:** Each layer consumes immutable artifacts from prior layers. L4+ never mutates L3; L5 never reinterprets L4 claims—it only composes them.

---

## 3. Layer-by-Layer Detail

### 3.1 L0 — Reconstruction

**Module:** `src/reconstruction/`

- Fetches transaction + trace via `ChainProvider` (Chainnodes implementation).
- Produces `ReconstructionOutput`: movements, gas accounting, execution outcome.
- Attribution pipeline (`attribution/`) builds execution frames and attributed logs.
- Persistent cache via `datastore/` (`.paralens_data/` default; `PARALENS_DATA_DIR` override).
- HyperSync wallet index for bulk tx discovery (`wallet_query/`).

**Outputs:** canonical transfers, frame tree, gas breakdown.

### 3.2 L1 — Evidence

**Module:** `src/l1_evidence/`

- Normalizes L0 output into `Evidence`: tx metadata, economic movements, non-value events, frames, logs.
- Separates economic vs non-economic movement classes.
- Feeds enrichment layer for AA, fee-on-transfer, diamond proxy edge cases (`enrichment/`).

### 3.3 L2 — TVFG (Token-Value Flow Graph)

**Module:** `src/l2_ledger/`

- Builds a directed graph of value flows.
- **Nodes:** addresses (EOAs, contracts).
- **Lanes:** asset identifiers (native ETH, ERC-20 per contract).
- **Edges:** individual value transfers with execution order, mint/burn flags, provenance.
- Invariants: lane conservation, ordering, origin certainty markers.

The TVFG is the geometric substrate for all structural reasoning in L3+.

### 3.4 L3 — Structure

**Module:** `src/l3_structure/`

**Scope tree:** Partitions TVFG edges into nested flow scopes (leaf scopes drive L4 detection).

**Structural primitives** (`StructuralPrimitiveKind`):

| Primitive | Meaning |
|-----------|---------|
| `LinearFlow` | Single-direction transfer |
| `ExchangeLeg` | Two-party swap in one scope |
| `MultiHopRoute` | Connected chain of ≥3 swap edges |
| `TransactionRoute` | Actor-neutral multi-hop route (synthesized) |
| `FeeRedirect` | Token tax / fee sub-flow re-entering tx target |
| `ClosedCycle` | Closed value loop without profit proof |
| `ProfitableClosedCycle` | Same-lane profit on closed cycle |
| `RoundTripEnvelope` | Borrow/repay structural envelope |
| `AmbiguousClosedSystem` | Closed system needing decomposition |
| `Residual` | Unclassified traced edges |

**Route synthesis** (`route_synthesis.rs`):

- Builds `TransactionRoute` from ambiguous swap blobs and cross-scope actor aggregation.
- Merges orphan `ExchangeLeg` primitives into routes when same actor.
- **Dedupes overlapping routes** (same actor + scope) to prevent L4 coverage conflicts.

**Fee redirect synthesis:** Detects reentrant emitters at `tx.to` with non-value events; creates `FeeRedirect` for qualifying scopes (supports FoT/tax token classification).

**Attribution context:** Tx signer, authority subject, smart-account status, actor candidates per scope.

### 3.5 L4 — Meaning

**Module:** `src/l4_meaning/`

**Structural detectors** (priority order):

1. `TransactionReverted`
2. `TaxExtraction` (from `FeeRedirect` primitives)
3. `CyclicArbitrage` (from `ProfitableClosedCycle`)
4. `CyclicExchange` (from `ClosedCycle`)
5. `TransactionRoute` (from `TransactionRoute` / route primitives)
6. `StructuralRoundTrip`
7. `StructuralSplitExchange`
8. `StructuralMultiHopExchange`
9. `StructuralExchange` (from `ExchangeLeg`)
10. `ClosedValueFlow`
11. `IdentityWrap` / unwrap
12. `LinearTransfer`

**Coverage invariant:** Each edge in a leaf scope must be exclusively claimed by exactly one motif (debug builds panic on conflict; release builds emit refusal motif).

**Semantic layer** (`semantic.rs`):

- Registry-backed upgrades: `StructuralExchange` → `ProtocolSwap`, etc.
- Semantic scopes for lending, LP, bridge, NFT, approvals.
- Mechanism-vs-strategy veto warnings when tax/mechanism motifs would be mislabeled as arbitrage.

**Motif kinds:** 40+ kinds spanning structural, protocol-proven, and semantic categories (see `src/l4_meaning/motif.rs`).

**Quality metrics:** `structural_motifs_without_registry` counts motifs closed structurally but not registry-proven.

### 3.6 L5 — Intent Composition

**Module:** `src/l5_composition/`

**Grammar model:** ~40 rules evaluated in **fixed priority order**. First match wins.

**Output:**

- `IntentComposition` with `fragments` (v2 multi-fragment support).
- `projected_intent` — single v1-compatible top-level label (what CLI/TUI display).

**Intent taxonomy** (`IntentKind`):

| Category | Intents |
|----------|---------|
| Movement | `SimpleTransfer`, `BatchTransfer`, `NonEconomic`, `ContractDeployment` |
| Wrap | `NativeWrapOnly`, `NativeUnwrapOnly` |
| Trading | `Swap`, `TaxedSell`, `AggregatedSwap`, `StructuralExchangeOnly`, `CyclicExchange` |
| DeFi positions | `LiquidityProvision`, `LiquidityRemoval`, `LendingDeposit`, `LendingWithdraw`, `Borrow`, `Repay`, `Liquidation` |
| Combined | `LeveragedPositionOpen`, `LeveragedPositionClose`, `LiquidationArbitrage` |
| Arbitrage | `Arbitrage`, `AtomicArbitrage`, `FlashFundedArbitrage` |
| Approvals | `ApprovalOnly`, `ApprovalAndAction` |
| Bridge | `BridgeOutLocal`, `BridgeInLocal`, `BridgeDeposit` |
| NFT | `NftPurchase`, `NftSale`, `NftTransfer` |
| Catch-all | `Batch`, `UnknownComplexFlow`, `TransactionReverted` |

**Arbitrage gate:** Requires `CyclicArbitrage` and/or `CrossPoolPriceConvergence` + route evidence. Vetoed when `TaxExtraction` is present (mechanism dominates strategy).

**Intent status:** `Proven` (all primary motifs registry-proven) → `PartiallyProven` → `Refused` / `Unsupported`.

### 3.7 L6 — Economic Outcome

**Module:** `src/l6_economic/`

**Scope:** Single-transaction only.

**Produces:**

- Actor inventory deltas (per lane).
- Position deltas (debt/collateral classification hooks).
- Structural profit (same-lane cycle profit when provable).
- Gas and protocol fee costs.
- Optional USD-priced deltas via pinned price snapshot.

**Explicitly refuses:**

- `realized_pnl` — requires multi-transaction inventory lots.
- `unrealized_pnl` — requires mark-to-market position state.

These belong to `position_accounting/` (future downstream engine).

**Pricing:** `economic_valuation.rs` builds block-pinned USD snapshots via RPC. Partial snapshots are common for illiquid/long-tail tokens.

---

## 4. Registry

**File:** `src/registry/ethereum_v1.yaml`  
**Loader:** `src/registry/` (YAML → `RegistryResolverImpl`, blake3 snapshot ID)

**Contents (approximate):**

- 57 curated contracts (routers, factories, wrappers, major protocols).
- 38 event signatures (Swap, Transfer, Deposit, etc.).
- 41 function selectors.

**Policy:**

- Registry **enriches** structural motifs; it is never required for structural classification.
- Does not enumerate every AMM pool—pools are inferred structurally from trace flows.
- Uniswap V4 pool manager + hook contracts are partially covered.
- `WalletTaxSent` event semantic exists in types but may lack verified YAML entries for all FoT tokens.

---

## 5. Entry Points & Tooling

### 5.1 `paralens` CLI

```bash
cargo run --bin paralens -- --chain ethereum <tx_hash>
```

Prints L0–L6 summary for a single transaction. Useful for debugging classification.

### 5.2 `fetch_wallet` CLI

```bash
cargo run --bin fetch_wallet -- <address> [--limit N] [--refresh]
```

- Fetches wallet tx index via HyperSync (cached in `.paralens_data/`).
- Classifies each tx through `analyze_transaction`.
- TUI (`classify_tui.rs`): table of `#, tx_hash, intent, fee, received, pnl, motifs`.
- Aggregates intent histogram on completion.

**Environment:**

| Variable | Purpose |
|----------|---------|
| `ENVIO_API_TOKEN` | HyperSync access |
| `CHAINNODES_API_KEY` / `TRACE_RPC_URL` | Trace RPC |
| `HYPERSYNC_URL` | Optional HyperSync endpoint |
| `PARALENS_DATA_DIR` | Cache root override |

### 5.3 Presentation Layer

**Module:** `src/presentation/economic.rs`

- Maps `TransactionAnalysis` → display rows (`WalletClassifyRowV2`).
- **Wallet "PnL" column** = `actor_after_gas_quote_value` (transaction-local USD net minus gas), **not** realized trading profit.

---

## 6. Classification Philosophy

### What the engine answers

> "What structurally happened in this transaction, and what is the best-supported canonical label?"

### What it does not answer (today)

> "Was this profitable MEV?" / "Is the bot rebalancing inventory?" / "What is the operator's strategy?"

### Example: 13-swap MEV bot transaction

Human label: *multi-path atomic MEV portfolio rebalancing*

Engine label: **`AggregatedSwap`** (PartiallyProven)

| Layer | Finding |
|-------|---------|
| L3 | 13 independent `ExchangeLeg` primitives (one per pool scope) |
| L4 | 13× `StructuralExchange` + 1× `IdentityWrap` (V4 hook) |
| L5 | `AggregatedSwap` via `rule_exchange_route` (many exchanges, same actor) |
| L6 | ~$0 net on priced assets, −$34 gas; 5 unpriced long-tail tokens |

**Why not `Arbitrage`:** No closed A→…→A cycle, no `CyclicArbitrage`, no `CrossPoolPriceConvergence` motif. Parallel inventory trades ≠ cyclic profit loop.

**Why not `TransactionRoute`:** Route synthesis requires a connected execution chain of ≥3 swaps. Parallel disconnected legs stay as separate exchange motifs.

---

## 7. Recent Work (V4 Classification Fix)

Completed improvements targeting mechanism-vs-strategy misclassification:

| Change | Layer | Purpose |
|--------|-------|---------|
| `FeeRedirect` primitive | L3 | Detect tax/FoT sub-flows |
| `TaxExtraction` detector | L4 | Mechanism motif before arbitrage |
| `TaxedSell` intent + grammar rule | L5 | FoT sells labeled correctly |
| Arbitrage veto when tax present | L5 | Prevents tax sells → Arbitrage |
| Actor candidate ranking (signer first) | L3 | Better actor attribution |
| Passive role exclusion in profit beneficiary | L4 | Pools not labeled as arb actors |
| Route merge + dedupe | L3/L4 | Orphan legs → routes; overlapping route dedupe |
| Golden L5 tests | tests/golden/ | Synthetic MEO/MEV acceptance |
| Mechanism veto warnings | CLI | Surfaces L4 quality issues |

**Bug fix:** L4 coverage panic from overlapping `TransactionRoute` primitives in same scope—fixed via route dedupe (L3) and local claim tracking (L4 `TransactionRouteDetector`).

---

## 8. Known Gaps & Limitations

### 8.1 Classification gaps

| Gap | Impact | Notes |
|-----|--------|-------|
| No `PortfolioRebalance` / `MEV` intent | Multi-leg bot txs → `AggregatedSwap` | Strategy underspecified |
| No parallel swap bundle primitive | 13 parallel swaps not grouped structurally | L3 sees independent legs |
| `AggregatedSwap` is catch-all | Loses protocol/strategy nuance | By design today |
| Registry pool coverage | Most swaps `StructurallyClosed`, not `Proven` | PartiallyProven dominates |
| FoT token registry entries | Tax detection depends on structural heuristics | `WalletTaxSent` topic unverified in YAML |
| Uniswap V4 hooks | Wrap detected; hook-specific swap semantics limited | IdentityWrap works |
| Crypto.com / exotic DEXes | Structural exchange only | No protocol-specific upgrade |
| Multi-user / AA batches | `Batch` or `UnknownComplexFlow` | Smart account attribution incomplete |
| Cross-chain | Local bridge motifs only | Remote evidence required for full bridge |

### 8.2 Economic gaps

| Gap | Impact |
|-----|--------|
| No realized/unrealized PnL | Bot wallet "PnL" column is tx-local net − gas |
| Single-tx scope only | Cannot value inventory acquired in prior txs |
| Partial price snapshots | Long-tail tokens unpriced (TRAC, PRIME, etc.) |
| Price fetch fails silently in some paths | `.ok()` swallow in classification |
| `economic_valuation.rs` monolith (~1000+ lines) | Hard to maintain/test in isolation |

### 8.3 Engineering gaps

| Gap | Impact |
|-----|--------|
| Debug instrumentation in source | `#region agent log` blocks in detector.rs, mod.rs, lib.rs, tax_extraction.rs — **should be removed** |
| `fetch_wallet` TUI detail panel | Missing actor, block, valuation/refusal detail |
| Live golden tests on cached txs | Synthetic tests only; no regression on real MEV txs |
| `position_accounting/` unwired | Module exists as contract; no replay engine |
| L5 v2 fragments underused | `projected_intent` still single label for display |
| Debug build panics on coverage conflict | Release builds degrade gracefully; debug builds crash |

### 8.4 Operational gaps

| Gap | Impact |
|-----|--------|
| Classification latency | ~2–3s per tx (trace RPC bound); 1000 txs ≈ 2+ min |
| No incremental wallet resume UX polish | `--resume-classify` exists but TUI could improve |
| Chain support | Ethereum mainnet focus; registry is chain-specific |

---

## 9. Test Coverage

| Suite | Focus |
|-------|-------|
| `tests/reconstruction/` | Pipeline smoke, attribution, cache, live integration |
| `tests/enrichment/` | AA, FoT, ERC777, diamond, selfdestruct, determinism |
| `tests/l2_tvfg/` | Nodes, lanes, edges |
| `tests/l3_scope/` | Scope tree structure |
| `tests/l3_primitives/` | Routes, cycles, flash, cross-scope merge, triangular arb |
| `tests/l4_motif/` | Per-detector, edge coverage, semantic, tax extraction |
| `tests/golden/` | L5 intent acceptance (kinds + actor assertions) |
| `tests/registry/` | Loader, resolver, validation, conflicts |
| `tests/value_flow/` | Phase 0/1 invariants |

**Not covered well:** End-to-end live txs from HyperSync cache, wallet-level economic aggregation, V4 hook swap paths, exotic DEX protocols.

---

## 10. Data Flow Example

```
tx 0xa0244dad... (13-swap MEV bot)
  │
  ├─ L0: 35 movements, 129 frames, 1.5M gas
  ├─ L2: 35 edges, 20 nodes
  ├─ L3: 51 scopes, 13 ExchangeLeg + LinearFlow + Residual
  ├─ L4: 16 StructuralExchange + 1 IdentityWrap + 1 LinearTransfer
  ├─ L5: AggregatedSwap (PartiallyProven, Medium)
  └─ L6: actor_usd_after_gas = −$34.56, 31/42 deltas priced
```

---

## 11. Recommended Roadmap

### Near-term (classification quality)

1. **Remove debug instrumentation** from L3/L4 source files.
2. **Add `ParallelSwapBundle` L3 primitive** — same actor, ≥N disconnected exchange legs, no inter-leg edges.
3. **Add L5 rule** `portfolio_rebalance` or `multi_venue_bundle` before `AggregatedSwap`.
4. **Registry expansion** — verified FoT/MEO entries, more V4 hook patterns.
5. **Live golden fixtures** — cache known MEV txs in `.paralens_data/`, assert intent + actor in CI.

### Medium-term (economics & UX)

1. **Split `economic_valuation.rs`** into snapshot, pricing, subject valuation modules.
2. **Honest wallet economic display** — rename "PnL" to "tx net (USD)" or similar; show gas separately.
3. **TUI detail panel** — actor, block, motifs, valuation refusals, rule explanation (`explain_rules`).
4. **Wire `position_accounting/`** — replay wallet tx history → realized PnL.

### Long-term (product)

1. Multi-chain registry snapshots.
2. L5 v2 multi-fragment display (primary + secondary intents per tx).
3. MEV bundle / builder payment detection.
4. Private mempool / Flashbots payment attribution.

---

## 12. Key Files Reference

| Path | Role |
|------|------|
| `src/analysis.rs` | L0→L6 orchestration |
| `src/reconstruction/` | Trace fetch, movements, attribution |
| `src/l2_ledger/` | TVFG builder |
| `src/l3_structure/` | Scopes, primitives, route synthesis |
| `src/l4_meaning/` | Detectors, motifs, semantic upgrades |
| `src/l5_composition/` | Grammar rules, intent composition |
| `src/l6_economic/` | Transaction economic outcome |
| `src/economic_valuation.rs` | USD price snapshots |
| `src/registry/ethereum_v1.yaml` | Curated protocol registry |
| `src/presentation/economic.rs` | Display models for CLI/TUI |
| `src/bin/paralens.rs` | Single-tx CLI |
| `src/bin/fetch_wallet.rs` | Wallet batch classifier + TUI |
| `src/position_accounting/` | Future multi-tx accounting (unwired) |
| `docs/ENGINE_REPORT.md` | This document |

---

## 13. Glossary

| Term | Definition |
|------|------------|
| **TVFG** | Token-Value Flow Graph — directed graph of value transfers |
| **Scope** | Partition of TVFG edges representing a coherent sub-flow |
| **Primitive** | L3 structural shape (ExchangeLeg, ClosedCycle, etc.) |
| **Motif** | L4 labeled claim over a scope (StructuralExchange, CyclicArbitrage, etc.) |
| **Intent** | L5 top-level transaction classification (Swap, Arbitrage, etc.) |
| **Mechanism** | Protocol-level behavior (tax redirect, wrap, flash loan envelope) |
| **Strategy** | Economic purpose (arb, rebalance, liquidation) — mostly inferred externally today |
| **StructurallyClosed** | Motif proven by invariants without registry |
| **Proven** | Motif backed by registry/protocol evidence |
| **PartiallyProven** | Intent with mix of structural + unproven motifs |

---

*This document reflects the codebase as of Paralens v0.1.0. Update when layers, rules, or registry coverage change materially.*
