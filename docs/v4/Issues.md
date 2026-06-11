# EPIC: Ethereum Mainnet Launch Readiness

## Goal

Reduce `UnknownComplexFlow` fallback rate below 2% and achieve production-grade deterministic intent classification for Ethereum mainnet.

---

# Issue 1 — Add AmbiguousClosedSystem Fallback Detector

## Type

Feature / Reliability

## Priority

P0

## Problem

`AmbiguousClosedSystem` primitives currently remain unhandled in L4, leaving edges unclaimed and causing transactions to fall into `UnknownComplexFlow`.

This creates unnecessary hard fallbacks even when the transaction structure is still economically meaningful as a transfer batch.

## Required Behavior

Convert each edge inside an `AmbiguousClosedSystem` primitive into individual `LinearTransfer` motifs.

This guarantees:

* no unclaimed edges
* graceful degradation
* deterministic fallback behavior

## Implementation

Possible approaches:

* Extend `LinearTransferDetector`
* OR add dedicated `AmbiguousClosedSystemDetector`

Logic:

1. Iterate all edges in primitive
2. Emit one `LinearTransfer` motif per edge
3. Preserve edge ownership semantics

## Expected Outcome

Transactions previously classified as:

* `UnknownComplexFlow`

Should now classify as:

* `BatchTransfer`
* `Batch`
* or other transfer-derived grammar intents

## Acceptance Criteria

* No `AmbiguousClosedSystem` leaves edges unclaimed
* Fallback rate decreases measurably
* Existing transfer tests continue passing
* Added regression tests for ambiguous star-shaped graphs

---

# Issue 2 — Implement Cross-Asset Closed-System Decomposition

## Type

Core Engine Feature

## Priority

P0

## Problem

Aggregator swaps (1inch, CowSwap routers, split swaps, executor patterns) form large multi-edge closed systems that are not decomposed into bilateral exchange relationships.

Current logic only emits `ExchangeLeg` for:

* exactly 2 edges
* exactly 2 lanes

This hides the actual economic swap structure.

## Required Behavior

Add decomposition logic capable of extracting bilateral exchange legs from larger closed systems.

## Proposed Algorithm

### Step 1 — Detect Conduit Nodes

Identify participants with:

* zero net delta across all lanes
* executor/router-like behavior

### Step 2 — Remove Conduit Temporarily

For each conduit:

* remove node virtually
* inspect remaining participant graph

### Step 3 — Detect Bilateral Exchanges

Find participant pairs where:

* participant A sends asset X and receives asset Y
* participant B sends asset Y and receives asset X
* no other participant participates in those lane pairs

### Step 4 — Emit ExchangeLegs

Emit:

* one `ExchangeLeg` per bilateral exchange
* preserve conduit edges as envelope/residual edges

### Step 5 — Residual Handling

Remaining undecomposable edges:

* remain `AmbiguousClosedSystem`

## Expected Outcome

Unlocks correct classification for:

* aggregator swaps
* split-route swaps
* multi-hop swaps
* router executor flows

## Acceptance Criteria

* Existing simple swaps remain unchanged
* 1inch sample transactions now emit `ExchangeLeg`
* Aggregator transactions classify as `AggregatedSwap`
* Residual ambiguous edges handled safely

---

# Issue 3 — Add AggregatedSwap Grammar Rule

## Type

Grammar Layer

## Priority

P0

## Problem

Transactions containing:

* multiple `StructuralExchange` motifs
* plus related `LinearTransfer` motifs

currently degrade into:

* `ApprovalAndAction`

instead of:

* `AggregatedSwap`

## Required Rule

Add:

* `rule_aggregated_swap_with_transfers`

Placement:

* immediately after `rule_swap`
* before legacy `rule_aggregated_swap`

## Rule Logic

1. Collect all `StructuralExchange` motifs
2. Find `LinearTransfer` motifs sharing actors
3. Bundle related transfers as primary evidence
4. Emit:

   * `IntentKind::AggregatedSwap`

## Acceptance Criteria

* Aggregator transactions no longer classified as `ApprovalAndAction`
* Related executor funding transfers grouped correctly
* Existing single-swap behavior unchanged

---

# Issue 4 — Verify Composite Lending Grammar Rules

## Type

Grammar Reliability

## Priority

P1

## Problem

Composite lending flows rely on:

* semantic motifs
* plus transfer motifs

Incorrect rule ordering can degrade classifications.

## Tasks

Verify ordering and behavior for:

* `rule_lending_deposit_with_transfers`
* `rule_repay_with_transfers`
* borrow/withdraw composite rules

Ensure:

* rules execute before generic single-value rules
* actor matching uses `same_actor`

## Acceptance Criteria

* Lending flows classify consistently
* Transfer motifs properly absorbed
* No regressions in existing lending tests

---

# Issue 5 — Complete Ethereum Registry Coverage

## Type

Registry Expansion

## Priority

P0

## Problem

Missing event entries prevent semantic motif generation for common DeFi actions.

## Required Additions

### Aave

* Aave V1 Repay
* Aave V2 events (verify completeness)

### Compound

* Compound V3 Supply

### ERC-4626

* Deposit
* Withdraw

### Optional Post-Launch

* Lido staking
* Rocket Pool staking

## Required Work

Add:

* `EventEntry`
* topic0 signatures
* field schemas
* emitter role mappings

File:

* `ethereum_v1.yaml`

## Acceptance Criteria

* Semantic motifs generated for all added events
* Registry loads without conflicts
* Regression tests added for each new protocol event

---

# Issue 6 — Finalize Schema-Driven Semantic Binding

## Type

Architecture / Registry Infrastructure

## Priority

P0

## Problem

Semantic edge binding still relies partially on hard-coded topic extraction logic.

This breaks portability across protocol versions.

## Required Work

### Complete FieldLocation Support

Use:

* `FieldLocation::Topic(u8)`

throughout semantic extraction pipeline.

### Refactor Binding Functions

Update:

* `bind_liquidation_edges`
* `bind_single_asset_event_edges`

to:

* consume registry schema
* fallback safely when schema absent

### YAML Schema Population

Populate field schemas for:

* liquidation events
* lending events
* borrow/repay events

## Acceptance Criteria

* No protocol-specific hardcoded topic assumptions required
* Aave V1 and V2 both bind correctly
* New protocols addable via registry only

---

# Issue 7 — Build Mainnet Benchmark Harness

## Type

Infra / QA

## Priority

P0

## Goal

Measure production readiness quantitatively.

## Required Features

### Transaction Sampling

Fetch:

* 1,000 recent Ethereum mainnet transactions

### Classification Runner

Run:

* full Paralens pipeline
* persist outputs

### Metrics

Compute:

* fallback rate
* intent distribution
* human agreement subset
* misclassification rate

### Persistence

Store:

* transaction hash
* classified intent
* fallback reason
* unresolved primitives

## Output

Generate:

* benchmark report
* CSV/JSON export
* launch metrics summary

## Acceptance Criteria

* Benchmark reproducible
* Metrics exportable
* Supports repeated runs after fixes

---

# Issue 8 — Launch Readiness Validation

## Type

Release Gate

## Priority

P0

## Goal

Validate production launch criteria.

## Required Metrics

* `UnknownComplexFlow` < 2%
* Human agreement > 95%
* Misclassification < 1%
* Top 10 DeFi protocol coverage complete

## Tasks

* Execute benchmark harness
* Review fallback transactions manually
* Verify registry completeness
* Produce launch report

## Deliverables

* launch metrics document
* sample transaction appendix
* known limitations list

## Acceptance Criteria

All launch thresholds satisfied.
