# Paralens Transaction-Local Behavior Engine — Architecture v2

> **Status.** Canonical. **Supersedes** `direction_correct_but_wrong_architecture.md`.
> **Scope.** *Strictly* one transaction in isolation. Block-level analytics, sandwich, JIT,
> backrun, bundle, and any cross-tx MEV reasoning are **out of scope** and explicitly removed.
>
> **Audience.** Engineers implementing L3–L7. Assumes L1 (canonical transfers) and L2
> (Geth `callTracer + withLog` attribution) already exist as documented in
> `execution_timeline_architecture.md` and `ENGINEERING.md`.
>
> **Posture.** Behavior-first, structurally deterministic, protocol-agnostic, MEV-resilient
> *without* cross-tx reasoning. Protocol knowledge is seasoning, never meat.

---

## 0. Why this rewrite exists

The previous architecture (`direction_correct_but_wrong_architecture.md`) had the right
*intent* — demote protocol identity to evidence, lift behavior to structure — but smuggled
semantics back in through three doors:

1. **L4 primitives were named after intents** (`PositionEntry`, `DebtRetirement`,
  `FlashFlow`). The names dictate that the detector decide *why* a topology occurred,
   not *what* the topology is. That re-introduces protocol-specific assumptions through the
   back door (e.g. "vault" is implicit in `PositionEntry`).
2. **L5 strategies inferred intent** (`LeverageOpen`, `Deleverage`, `Liquidation`).
  These collapse multi-action transactions into one human label, which is exactly what
   the user banned.
3. **L5.5 introduced cross-tx MEV reasoning** as a first-class layer. That violates the
  transaction-local constraint and contaminates the determinism model with block context.

This document fixes all three by rewriting L3–L7 against a single non-negotiable rule:

> **L3, L4 and L5 are pure functions of `(EnrichedTransferStream, ExecutionGraph)` for one
> transaction. They never read protocol identity, block context, prior transactions, oracle
> state, prices, or wall-clock time. L6 emits a *vector* (never a single label). L7 is the
> only layer with external inputs (prices).**

---

## 1. Architecture Audit Phase (existing design)

Per layer: **A.** hidden assumptions · **B.** broken invariants · **C.** grammar/detection
failures (deep on L4/L5) · **D.** missing transaction-local edge cases.

### 1.1 L1 — Canonical Transfers

**A. Hidden assumptions.**

- *None significant.* L1 already treats EVM execution as ground truth (frame-attributed via
`callTracer + withLog`, per `execution_timeline_architecture.md`).
- One latent assumption: that "a transfer" is fully captured by `(from, to, asset, amount, origin, frame_index)`. **Fee-on-transfer (FoT)** tokens and **rebasing** tokens make
the *received* amount diverge from the *emitted* `Transfer.value`. L1 already records
the emitted log as truth; downstream layers must not assume `actor_balance_delta == Σ(transfers_in) − Σ(transfers_out)`.
- ERC-777 hooks (`tokensReceived` / `tokensToSend`) can re-enter and emit additional
Transfer logs. L1 captures every log; the assumption is that hooks fire as additional
Transfer events with their own frame index. Confirm in the conformance suite.

**B. Broken invariants.**

- None at the L1 contract itself. The invariant `attributed_log_count == receipt_log_count` is already validated.
- **Soft invariant violated downstream:** "balance conservation per cluster" fails for
FoT/rebasing tokens; the previous L4 detectors implicitly relied on it.

**C. N/A** — L1 has no grammar/detection.

**D. Missing edge cases.**

- ERC-777 reentrant hooks reordering the *logical* order of value movements while
preserving log_index order — L1 must not collapse them into a single transfer.
- `SELFDESTRUCT` to a contract whose `tokensReceived` hook fires inside the same tx —
treat as native transfer at frame exit (already covered).
- Native ETH refunded via `call.value(0)` with calldata — already covered as a
`CallValue` transfer with `value = 0` filtered at canonicalization.

### 1.2 L2 — Signal Enrichment

**A. Hidden assumptions.**

- The previous design says `protocol_hints` are "weak evidence" but then allows L4 to use
them as a **tie-breaker**. *That is decision authority by another name.* If two
topologies score identically the system has insufficient information; reaching for a
protocol hint to break the tie smuggles semantic authority back into L4.
- `HintSource::EventSignature` is dangerously close to protocol identity: knowing a log
has topic `0xd78ad95f...` (Uniswap V2 Swap) is functionally identical to "this is
Uniswap V2".

**B. Broken invariants.**

- "L4 never decides on protocol identity" is silently violated by tie-breaking and by
`EventSignature` hints.

**C. N/A.**

**D. Missing edge cases.**

- Bytecode fingerprints collide for forked clones (intentional under the previous design,
but the system never specifies *what to do* when one address fingerprints to multiple
protocol kinds — currently emits both as low-confidence hints, which downstream code
has to handle but doesn't).
- Calldata sighash (`[u8; 4]`) is *also* a structural signal but L2 conflates it with
protocol identity. Sighash is fine as **execution structure** evidence; it must never
enter classification logic.

### 1.3 L3 — Execution Structure (clusters + causal graph)

**A. Hidden assumptions.**

- "**Economic** vs **NonEconomic** cluster" carries semantic weight. Calling a cluster
`NonEconomic` *because* it's a gas refund or dust self-transfer is already a semantic
decision dressed up as structure. The correct framing is: clusters are structural;
filters live in L4 and are explicit.
- "Primary actor" is defined as the cluster's `execution_caller`. That breaks under
delegatecall (the executing context is the proxy, not the user) and under
aggregator routers (the actor is the router, not the EOA).

**B. Broken invariants.**

- *Partition invariant ("every L1 transfer ∈ exactly one cluster")*: holds, **but** if a
transfer is filtered out of L4 because it's in a `NonEconomic` cluster, the partition
is silently violated for any downstream layer that expects to see every transfer.
- *Causal `Enables` edge*: previously defined as "asset X output of A is consumed as
asset X input of B". Under FoT tokens the *amounts* don't reconcile, so `Enables`
may incorrectly fail. Edges must be defined on **(asset, frame-temporal precedence,
same-actor or same-pool)**, not on amount equality.

**C. N/A** — L3 has no semantic grammar (and must not).

**D. Missing edge cases.**

- Re-entrant clusters: A→B→A creates a cluster that is logically two distinct economic
steps but shares one `execution_caller`. Clustering by `(host_trace_depth, execution_caller, temporal_gap)` collapses them. Use trace **path prefix** rather
than caller identity to disambiguate.
- Multi-asset swaps in one frame (e.g. 1inch fillOrder consuming three tokens, emitting
one) produce one cluster with multi-asset I/O. Previous L4 expected binary I/O.
- Internal call failures inside a successful tx (a sub-call reverts, parent catches and
continues) produce frames whose logs are *absent* (Geth strips them) but whose value
transfer never occurred. The cluster geometry is *correct* by construction; downstream
layers must not assume "frame exists ⇒ transfers occurred".

### 1.4 L4 — Behavioral Primitive Detection (CRITICAL)

This is where the previous design fails most.

**A. Hidden assumptions.**

- **Naming = intent.** `PositionEntry`, `DebtRetirement`, `FlashFlow` are *interpretations*,
not topologies. Two topologies that look identical may reasonably be classified
differently:
  - WETH `deposit()`: ETH in, WETH out, mint from `0x0`.
  - Aave `aWETH` mint: WETH in, aWETH out, mint from `0x0`.
  Under "PositionEntry" both should match, but the previous detector for `DebtRetirement`
  references the existence of a "debt token", which is a **semantic** concept.
- `**pool: Address` field on `AssetExchange`.** A "pool" is a semantic role. The
topologically-correct field is `counterparty: Address` (the address on the other side  
of the actor's transfers within the cluster).
- `**primary_actor`.** Defined ambiguously. Under aggregator routers, the *user* never
appears in cluster transfers — the router does. Picking the router as the actor is
technically correct topologically but produces nonsense in the user's mental model.
This must be split into `actor` (always the cluster's net-flow center) and
`beneficiary` (always the EOA at the trace root, or the address in a `Transfer`
whose counterparty is the router and whose net flow matches the cluster's net flow).

**B. Broken invariants.**

- **"Detection uses topology only"** is violated by the `DebtRetirement` rule
("look for burn to 0x0 + counterparty receives different asset"). The rule is
topological, but the *name* implies the detector decided this is debt — which
requires knowing what a debt token is. Same topology occurs for **token redemptions**
(e.g. yvUSDC withdraw burns yvUSDC, releases USDC).
- **"Same topology → same primitive"** is violated because:
  - 2-leg swap A→B→C emits two `AssetExchange` primitives. Same topology occurs in a
  cyclic arb A→B→A (different intent, same shape). The detector cannot tell them
  apart, so it shouldn't try.
  - `FlashFlow` requires `amount_repaid >= amount_borrowed`. **Aave V3** flashloans
  repay *more* than borrowed (premium). **Balancer** flashloans repay *exactly*
  borrowed. **Maker DSS Flash** rebates can produce `repaid < borrowed + fee` for
  insiders. Hard inequality breaks; must be **structural round-trip with shared
  causal lineage**, fee inferred from delta.
- **"Different topologies → different primitives"** is violated because:
  - A Uniswap V2 swap and a 1inch fillOrder both reduce to "actor sends X, receives Y".
  Both detect as `AssetExchange`. Good.
  - But a *flashloan + swap + repay* in one cluster (Balancer flashloan-and-act) where
  the trace hides the round-trip inside one frame: the actor's *net* flow is just a
  swap (X in, Y out), so it detects as `AssetExchange`. The flashloan is invisible.
  The detector silently degrades. Must be detected at cluster *or* sub-cluster
  granularity using all frame-level transfers, not just net.

**C. Grammar / detection failures (deep).**

- **Topology-only purity is violated.**
  - `detect_asset_exchange` uses `inbound.difference(&outbound)`. This is set arithmetic
  on `AssetId`; it ignores **counterparty identity**. A cluster where actor sends
  USDC to address X *and* receives USDC from address Y is *not* a swap (it's two
  linear transfers); the current rule may classify it as `AssetExchange(USDC→USDC)`
  if `unique_in/unique_out` are computed wrong, or silently emit nothing.
  - The detector must require `counterparty` identity — every actor outflow and inflow
  in a swap must share the *same* counterparty within the cluster.
- `**detect_debt_retirement`** (paraphrased): "look for burn to 0x0 + third-party
beneficiary". It conflates:
  - liquidation (third-party burns victim's debt, receives victim's collateral)
  - self-repay-and-withdraw (actor burns own debt, receives own collateral)
  - vault redemption (actor burns shares, receives underlying — not debt at all)
  Topology cannot distinguish these without a notion of "debt token" — which is
  semantic. The fix: **stop trying**. Emit pure topology (`ZeroBurn` + counterparty
  pattern) and let L6 decide whether to *label* it as liquidation, given confidence
  signals.
- **No primitive for asymmetric multi-asset clusters** (e.g. 3-asset Curve swap, batched
Cowswap fill). Falls through to `Unclassified`, losing signal.
- **No primitive for "same-asset round-trip with profit"** vs "same-asset round-trip
with loss" — both are `FlashFlow` with `fee >= 0`. A profitable round-trip
(`amount_repaid < amount_received` for the actor's perspective; or
`actor_received > actor_returned`) is *the* topological signature of arbitrage with
borrowed capital. Currently lost.

**D. Missing edge cases (transaction-local only).**

- **Internal call reordering** under reentrancy: actor's frame stack interleaves with
hook frames, producing multiple sub-clusters that look like distinct primitives but
are causally coupled.
- **Delegatecall masking**: actor's logs emit at proxy.address, but the executing
contract is the implementation. L4 detectors that key on `log.address` for
"counterparty" identity are wrong. Must use `frame.to` (implementation) under
delegatecall and `frame.from` for the *caller*.
- **Multi-asset swap in one tx** (Curve metapool, Balancer batchSwap): single cluster,
N inputs, M outputs, N+M ≥ 3. Previous primitives have no shape for this.
- **Vault compounding in a single tx**: vault `harvest()` claims rewards, swaps to
underlying, and reinvests, all in one tx. Multiple clusters chained by `Enables`,
but no single cluster maps to a recognizable primitive — the topology is "asset X in,
same asset X out, more shares minted".
- **Flashloan + swap + repay in one cluster** (Balancer "flashloan and act"): all three
steps share the executing context, so cluster boundary may collapse.
- **ERC-777 hooks**: a hook fires another transfer mid-cluster, changing the topology
shape from binary to ternary.
- **Proxy / delegatecall indirection**: the *executing* address differs from the
*log-emitting* address. Counterparty identity must be reduced to the **set of
addresses that touched cluster transfers**, projected through delegatecall.
- **Atomic multi-step** (deposit + borrow + swap + supply elsewhere): one tx, multiple
clusters; previous L5 may collapse into `LeverageOpen`. Must remain decomposed.

### 1.5 L5 — Strategy Composer (CRITICAL)

**A. Hidden assumptions.**

- **Strategy names assume intent.** `LeverageOpen`, `Deleverage`, `Liquidation` are
intents, not compositions of structure. `[PositionEntry, FlashFlow, AssetExchange, DebtRetirement] ⇒ LeverageOpen` is true *most* of the time; it is *false* for a
rescue-and-rebalance, a flash-funded migration, a refinance, or any of dozens of
other intents that share the same primitive sequence.
- `**MultiHopSwap` vs `CyclicArbitrage`** are distinguished only by whether the start
and end assets coincide. That is **state-dependent semantics**: an A→B→A trade may
be a hedged round-trip (no profit), a deliberate fee leak (loss), or an arbitrage
(profit). Topology cannot tell us which without prices.

**B. Broken invariants.**

- **"Strategies are grammars over L4 primitives"** is half-true. The grammars produce
strings of primitive *types* with no constraints on counterparty/asset/causal
consistency. Without those constraints, false positives are guaranteed.
- **"No cross-transaction reasoning"** is preserved. Good.

**C. Grammar / detection failures (deep).**

- The grammar is a **flat lookup table** — no formal grammar with non-terminals,
no alignment/disambiguation, no reasoning about partial matches. A tx with
`[AssetExchange, AssetExchange, AssetExchange, FlashFlow, FlashFlow]` (an arb done
through three pools using two flashloans) matches **none** of the patterns and falls
to `ComplexPositionManagement` or `Unclassified`.
- **Single-output collapse.** L5 emits *one* `SingleTxStrategy` for the whole tx.
Multi-intent atomic transactions are misrepresented. Must emit a *set* of grammar
matches with explicit composition.
- **No confidence.** Every grammar match is binary (matches or doesn't). A 1-edit
match (one extra primitive, one missing) gets no signal.

**D. Missing edge cases.**

- A user calls a router that internally does swap → repay → withdraw → swap → deposit:
primitives present but no L5 pattern matches because order/count is unusual.
- A flashloan that funds five separate sub-actions (liquidate, swap, repay, withdraw,
swap-back) — no `FlashFundedBatch` pattern accommodates five `ops`.
- A nested flashloan (flashloan inside flashloan, both repaid): two `FlashFlow`s
with overlapping causal lineage; no current pattern.

### 1.6 L5.5 — Bundle Detector

**Removed entirely.** All cross-tx reasoning is out of scope per the user's hard
constraint. Sandwich, JIT, backrun, and bundle detection are excised. Any future
multi-tx work must be a *separate subsystem*, not a layer of this engine.

### 1.7 L6 — Multi-dimensional Profile

**A. Hidden assumptions.**

- `MevClass` mixes single-tx structural MEV (CEX arb, atomic arb) with cross-tx
patterns (Sandwich, JIT, Backrun). Cross-tx MEV must be removed.
- `BehaviorClass::Liquidation` is not topologically defined. Same shape can be
redemption or migration; L6 must treat liquidation as a *labeling* (with confidence)
on top of a topology, not as a primary class.
- `protocol_tags: Vec<ProtocolHint>` is fine for UI, but the previous spec doesn't
say protocol tags **never** influence the other classification dimensions. They must
be strictly cosmetic at L6.

**B. Broken invariants.**

- Determinism: a vector profile derived from non-deterministic confidence aggregation
(e.g. averaging hint confidences) is fine **if** the aggregation is total-ordered;
the previous spec leaves this unspecified.

**C. Grammar / detection failures.**

- Single `BehaviorClass` enum forces choice. Must be a **multiset**.

**D. Missing edge cases.**

- A tx that is simultaneously a token approval, a swap, and a transfer (multicall)
cannot be cleanly represented by one `BehaviorClass`.

### 1.8 L7 — Economic Attribution

**A. Hidden assumptions.**

- `pnl_usd` requires external prices. The previous spec says this is the only external
dependency, which is correct, but doesn't enforce **price-source determinism**: same
tx, same price oracle (with version pinning), same output. Otherwise determinism
fails.
- `Σ(pnl_usd across all actors) ≈ 0`. Approximate equality is undefined precision.
Must be: equality up to the tx's gas + protocol-fee + slippage budget, with each
component itemized.
- "Cost basis" is mentioned implicitly via "revenue/costs" but a transaction-local
layer cannot know cost basis. **Realized PnL must be transaction-local** (within-tx
net delta only); cross-tx cost basis is an L8 concern (out of scope).

**B. Broken invariants.**

- Approximate-zero is unverifiable without explicit error bounds.

**C. N/A.**

**D. Missing edge cases.**

- ETH gas paid in non-USD: native cost; price the gas in USD using the same oracle
as everything else for sum consistency.
- Self-paying gas (an account-abstraction paymaster paying gas for the user) — the
*gas-paying actor* is not necessarily the *transaction sender*. L7 must pull this
from the AA EntryPoint logs (which appear as ordinary L1 transfers).

---

## 2. Correctness Stress Test Phase

### 2.1 Scenario A — Protocol Obfuscation

> Unknown router contract mimics Uniswap behavior. No recognizable protocol signature.

**Required behavior.** Classify correctly using only structure.

**Failure of previous design.**

- L2 emits zero `ProtocolHint`s (no registry match, no event signature match for the
custom router). L4 still detects `AssetExchange` topologically — *but* the spec
permits hint-based tie-breaking, so an *adversarial* clone could emit Uniswap-V2-shaped
events (`Swap(...)`) and mislead the labeler. Detection logic itself is correct;
*labeling* corrupts.

**Corrected behavior.**

- L4 detects `BinaryExchangeMotif` purely from `(actor, counterparty, asset_in, asset_out)`. No hints consulted.
- L6's `protocol_tags` remains empty (or contains only the bytecode fingerprint as a
*forensic* tag, never a classifier input).
- The transaction is classified identically to a known router with the same topology.

**Test fixture.** Synthetic tx with a fresh deploy of UniV2 bytecode + random salt, no
registry entry, no event signature whitelisted. Expect identical L4–L6 output to a
real UniV2 swap.

### 2.2 Scenario B — Multi-Intent Single Transaction

> One tx contains: flashloan + swap + borrow + repay + vault deposit.

**Required behavior.** Do not collapse into one semantic label.

**Failure of previous design.**

- L5 grammar has no rule that matches `[FlashFlow, AssetExchange, PositionEntry/borrow, DebtRetirement, PositionEntry/vault]`. Falls into `ComplexPositionManagement` or
`Unclassified`. Information loss.
- L6 picks one `BehaviorClass`. Forced collapse.

**Corrected behavior.**

- L4 emits a multiset of motifs:
`{ RoundTripMotif×1, BinaryExchangeMotif×1, MintAgainstAssetMotif×2 (borrow + vault),    BurnForAssetMotif×1 (repay) }`.
- L5 matches multiple grammar productions in parallel (round-trip envelope, swap,
paired mint/burn). Output: a *set* of grammar tags, each with confidence and
coverage (which primitives it consumes). Primitives covered by multiple tags are
reported as ambiguity, not collapsed.
- L6 outputs `behaviors: { Swap, FlashFunded, NetSupplyIncrease, NetDebtIncrease, NetDebtDecrease }` as a multiset. No single label.

### 2.3 Scenario C — Proxy / Delegatecall Masking

> Execution flow hidden behind proxies.

**Required behavior.** Reconstruct correct transfer graph regardless.

**Failure of previous design.**

- Cluster `primary_actor` is `execution_caller`. Under delegatecall, `execution_caller`
is the proxy, not the implementation. Counterparty inference based on `caller`
identity becomes inconsistent across delegatecall boundaries.
- L4 `pool: Address` field is the proxy address (not the underlying logic), so two
swaps that hit the same logic via different proxies appear as different
counterparties. (This may be desirable or not; the spec doesn't say.)

**Corrected behavior.**

- L1 already attributes logs to `frame.to` (implementation under delegatecall) per
`execution_timeline_architecture.md` §3.4 invariant. Counterparty in L4 is defined
as the **call-stack-projected counterparty**: the address opposite the actor in
every transfer, *modulo* delegatecall (i.e., the storage-owning address, which is
the proxy). For native ETH `value` transfers attributed at frame entry, `from` is
the parent frame's `to`; for ERC-20 transfers in delegatecall, `log.address` is the
proxy. We use **the proxy** as the counterparty identity (storage-owning address),
*not* the implementation, because state changes occur at the proxy. This is a
structural choice, documented as an invariant.

### 2.4 Scenario D — State-Dependent Behavior

> Same structure, different economic meaning depending on external state.

**Required behavior.** L4–L5 must not assume state-aware semantics.

**Failure of previous design.**

- `CyclicArbitrage` requires `profit_asset: AssetId`. "Profit" requires a price model.
L5 has no price oracle, so it assumes the *opening asset* is the profit asset, which
is wrong for hedged round-trips, wrong for losing arb attempts, and wrong for any
non-equal-asset round-trip.

**Corrected behavior.**

- L5 emits `CyclicFlow` (structurally: a sequence of binary exchanges whose asset graph
has a cycle). It does **not** label profit. L7 computes `Δ(actor, asset_i)` for every
asset i in the cycle and applies prices to determine PnL. The *labeling* "profitable
arbitrage" emerges at L6 from the conjunction of `CyclicFlow` (L5) **and** `pnl_usd
  > 0` (L7), with confidence proportional to the price-oracle confidence.

---

## 3. Architecture Rewrite Phase

### 3.0 Layer matrix (corrected)


| Layer | Role                                | Inputs                                  | Outputs                             | External dep               |
| ----- | ----------------------------------- | --------------------------------------- | ----------------------------------- | -------------------------- |
| L1    | Canonical transfers (sealed)        | EVM execution (Geth callTracer+withLog) | `Vec<CanonicalTransfer>`            | RPC                        |
| L2    | Signal enrichment (weak evidence)   | L1 + traces/logs                        | `Vec<EnrichedTransfer>` + Hints     | Static registry (optional) |
| L3    | Execution graph (pure structure)    | L2                                      | `ExecutionGraph` (clusters + edges) | None                       |
| L4    | Topological motifs (pure topology)  | L3                                      | `Vec<TopologicalMotif>`             | None                       |
| L5    | Grammar composition (intra-tx only) | L4                                      | `GrammarReport` (set of matches)    | None                       |
| L6    | Classification vector               | L4 + L5 + L7 (read-only)                | `TransactionProfile`                | None                       |
| L7    | Economic attribution                | L1 + L4 (for actor/asset boundaries)    | `EconomicSummary`                   | Prices                     |


**Strict layer rules:**

- L4 may not read L2 hints, L5, L6, L7, prices, block number, prior tx, oracle state.
- L5 may not read L2 hints, L6, L7, prices.
- L6 may read L4, L5, L7. It may read L2 hints **only** for cosmetic tags
(`protocol_tags`), never for classification.
- L7 may read L4 (to know what an "actor" is) and L1. It may read prices.

### 3.1 L1 — Canonical Transfers (unchanged, sealed)

Already canonical in `execution_timeline_architecture.md`. No changes.

```rust
pub struct TransferStream(Vec<CanonicalTransfer>);
```

### 3.2 L2 — Signal Enrichment (refactored)

```rust
pub struct EnrichedTransfer {
    pub transfer_ref: TransferRef,
    pub frame_index: usize,                      // from attribution
    pub call_type: CallType,                     // CALL | STATICCALL | DELEGATECALL | CREATE | CREATE2 | SELFDESTRUCT
    pub caller: Address,                         // frame.from
    pub storage_owner: Address,                  // proxy under DELEGATECALL, callee otherwise
    pub sighash: Option<[u8; 4]>,                // structural; never used as protocol identity
    pub event_signature: Option<B256>,           // structural; never used as protocol identity
    pub hints: ProtocolHints,                    // weak evidence, OPAQUE to L3-L5
}

pub struct ProtocolHints {
    inner: Vec<ProtocolHint>,                    // private; access only via methods L6 uses
}

pub struct ProtocolHint {
    pub kind: ProtocolKind,
    pub confidence: f32,                         // [0.0, 1.0]
    pub source: HintSource,                      // StaticRegistry | BytecodeFingerprint | EventSignatureRegistry
}
```

**Rule.** `ProtocolHints` is a *type-system-enforced* opaque container. Only L6 may
extract `Vec<ProtocolHint>` from it (via `ProtocolHints::for_cosmetic_tags()`).
L3/L4/L5 receive it as a phantom-typed value they cannot inspect.

```rust
impl ProtocolHints {
    pub(crate) fn new(hints: Vec<ProtocolHint>) -> Self { Self { inner: hints } }
    pub fn for_cosmetic_tags(&self) -> &[ProtocolHint] { &self.inner }   // L6 only
    // No other public accessors. Compile-time guarantee.
}
```

This is the single technical mechanism that makes "L4 cannot use protocol identity"
non-violable: there is no API to do so.

**Sighash and event signatures** stay on `EnrichedTransfer` as **structural** signals,
not protocol signals. They may be used by L4 only as **cluster-boundary anchors** (e.g.
distinguishing a `transfer()` call from a `transferFrom()` call when reconstructing
who initiated a movement). They must never appear as decision keys for primitive
classification.

### 3.3 L3 — Execution Graph (pure structure)

```rust
pub struct ExecutionGraph {
    pub clusters: Vec<Cluster>,
    pub edges: Vec<CausalEdge>,
}

pub struct Cluster {
    pub id: ClusterId,
    pub trace_path_prefix: TracePath,            // canonical identity
    pub frame_span: (usize, usize),              // [start_frame_index, end_frame_index)
    pub transfer_refs: Vec<TransferRef>,
    pub participating_addresses: BTreeSet<Address>,
}

pub struct CausalEdge {
    pub from: ClusterId,
    pub to: ClusterId,
    pub kind: EdgeKind,
}

pub enum EdgeKind {
    /// Cluster `to` is a child frame of cluster `from`.
    FrameContains,
    /// Asset `a` produced into address `x` in cluster `from`, consumed from `x` in cluster `to`.
    /// Defined on (asset, address, frame ordering); amount is NOT required to match (FoT-safe).
    AssetHandoff { asset: AssetId, via: Address },
}
```

**Clustering algorithm (deterministic).**

- Group consecutive frames whose `trace_path` shares a common prefix and whose
`(executing_context, depth)` form a contiguous run.
- A new cluster begins when: (a) `trace_path` diverges from the prior frame's prefix,
(b) the current frame returns to a depth strictly less than the prior, **or**
(c) the frame is a top-level child of the transaction root.
- The grouping is documented as a total order; ties (rare) broken by `frame_index`.
- **No "Economic vs NonEconomic" partition.** L4 emits motifs for every cluster; the
`LinearTransfer` motif handles "this cluster is just a value movement". Filtering
is at the consumer (L6 may treat dust differently; L4 does not).

**Causal edges.** `AssetHandoff` is defined on `(asset, via)` *without* amount equality
to be FoT-safe. This means `Enables` semantics is "asset of kind A flowed into address
X in cluster i, then *some* amount of A flowed out of X in a strictly later cluster j",
which is a graph-reachability statement, not a balance equation.

### 3.4 L4 — Topological Motifs (CRITICAL REWRITE)

L4 emits **structural motifs** keyed on transfer *topology* and the **mint/burn
signature** (via `from = 0x0` / `to = 0x0` already in canonical transfers). Names are
*deliberately structural* — they describe shapes, not intents.

```rust
pub enum TopologicalMotif {
    /// Two distinct assets exchanged at one counterparty inside one cluster.
    /// Topology:
    ///   - actor → counterparty: amount_in of asset_in
    ///   - counterparty → actor: amount_out of asset_out
    ///   - asset_in != asset_out
    ///   - no other inflow/outflow for actor inside this cluster
    BinaryExchange {
        cluster: ClusterId,
        actor: Address,
        counterparty: Address,
        asset_in: AssetId,
        asset_out: AssetId,
        amount_in: U256,
        amount_out: U256,
    },

    /// One actor sends one asset, receives a NEWLY-MINTED asset from one counterparty
    /// inside one cluster.
    /// Topology:
    ///   - actor → counterparty: amount_consumed of asset_consumed
    ///   - 0x0 → actor: amount_minted of asset_minted             (mint event)
    ///   - asset_minted is "controlled" by counterparty
    ///     (counterparty is the contract whose call frame owns the cluster AND
    ///      mint event log.address == counterparty's storage_owner)
    MintAgainstAsset {
        cluster: ClusterId,
        actor: Address,
        counterparty: Address,
        asset_consumed: AssetId,
        asset_minted: AssetId,
        amount_consumed: U256,
        amount_minted: U256,
    },

    /// Reverse of MintAgainstAsset: actor returns minted asset (which is BURNED at
    /// counterparty), receives an asset back.
    /// Topology:
    ///   - actor → counterparty (or actor → 0x0): amount_burned of asset_burned
    ///   - counterparty → actor: amount_received of asset_received
    BurnForAsset {
        cluster: ClusterId,
        actor: Address,
        counterparty: Address,
        asset_burned: AssetId,
        asset_received: AssetId,
        amount_burned: U256,
        amount_received: U256,
    },

    /// A third-party-initiated burn: actor benefits from a burn whose source is NOT actor.
    /// Topology:
    ///   - victim → 0x0 (or victim → counterparty as burn): amount_burned of asset_burned
    ///   - counterparty → actor: amount_redeemed of asset_redeemed
    ///   - actor != victim
    /// This is the structural signature of *any* third-party debt-write-down or
    /// share-redemption-on-behalf-of-other (liquidation, forced unwind, governance
    /// callback, social recovery). L4 does NOT name the intent.
    ThirdPartyBurnRedemption {
        cluster: ClusterId,
        actor: Address,
        victim: Address,
        counterparty: Address,
        asset_burned: AssetId,
        asset_redeemed: AssetId,
        amount_burned: U256,
        amount_redeemed: U256,
    },

    /// Same-asset round trip across two or more clusters with shared causal lineage.
    /// Topology:
    ///   - cluster_i: counterparty → actor, asset X, amount_received
    ///   - cluster_j (j > i): actor → counterparty, asset X, amount_returned
    ///   - cluster_i and cluster_j connected via a causal path of FrameContains and/or
    ///     AssetHandoff edges
    /// `delta = signed(amount_returned) - signed(amount_received)`. May be positive
    /// (premium paid), zero (Balancer-style), or negative (rebate / arbitrage profit).
    /// L4 does NOT classify this as flashloan.
    RoundTrip {
        clusters: (ClusterId, ClusterId),
        actor: Address,
        counterparty: Address,
        asset: AssetId,
        amount_received: U256,
        amount_returned: U256,
        delta: I256,
    },

    /// Unidirectional value movement: one transfer, no reciprocation in any cluster.
    LinearTransfer {
        cluster: ClusterId,
        from: Address,
        to: Address,
        asset: AssetId,
        amount: U256,
    },

    /// N-asset exchange at one counterparty (e.g. 3-asset Curve add_liquidity).
    /// Topology:
    ///   - actor → counterparty: { (asset_i, amount_i) }_{i=1..N}
    ///   - counterparty → actor: { (asset_j, amount_j) }_{j=1..M}
    ///   - inflow_assets ∩ outflow_assets = ∅
    ///   - one of the sides may be a single asset (binary swap is a special case;
    ///     when N==M==1 we emit BinaryExchange instead for canonical form).
    MultiAssetExchange {
        cluster: ClusterId,
        actor: Address,
        counterparty: Address,
        inflows: Vec<(AssetId, U256)>,
        outflows: Vec<(AssetId, U256)>,
    },

    /// Cluster touched by actor but no recognizable motif. Records the canonical
    /// topology signature so L6 / future motifs can disambiguate without re-running L3.
    AmbiguousFlow {
        cluster: ClusterId,
        signature: TopologySignature,
        reason: AmbiguityReason,
    },
}

pub struct TopologySignature {
    /// Canonical hash over (sorted inflows by (counterparty, asset, amount-bucket),
    /// sorted outflows similarly, mint flags, burn flags, FoT delta sign).
    pub hash: B256,
    /// Human-readable shape descriptor for forensic logging only.
    pub shape: ShapeDescriptor,
}

pub enum AmbiguityReason {
    OverlappingMintAndBurn,
    NoCounterpartyConsensus,
    AmountInvariantViolated,    // FoT or rebase suspected
    MultiActorCluster,
    Reentrant,
    Other(&'static str),
}
```

**What changed vs. previous L4.**

- `AssetExchange` → `BinaryExchange` (counterparty is structural, not "pool").
- `PositionEntry` → `MintAgainstAsset` (no semantic claim of "position").
- `PositionExit` → `BurnForAsset` (no semantic claim of "exit").
- `DebtRetirement` → `ThirdPartyBurnRedemption` (covers all third-party-burn topologies
without naming intent).
- `FlashFlow` → `RoundTrip` (signed `delta` instead of presumed `fee`; no fee-vs-rebate
presumption; works for Balancer/Aave/Maker/Uniswap V3 flash callback uniformly).
- `ValueMovement` → `LinearTransfer` (unchanged in shape).
- New: `MultiAssetExchange` (N→M asymmetric).
- New: `AmbiguousFlow` with structured reason and hash (replaces `Unclassified` with a
forensic record so future L4 versions can be evaluated against legacy traces).

**Detection rules (pure topology).**

```rust
fn detect_motif(cluster: &Cluster, graph: &ExecutionGraph, transfers: &[EnrichedTransfer])
    -> Vec<TopologicalMotif>;
```

- **Step 1: extract per-actor net-flow projection.** For each address that appears as
`from` or `to` in any transfer in the cluster, compute the multiset
`{ (counterparty, asset, signed_amount) }`. The "actor" is the address whose
cardinality of distinct counterparties is ≤ 1 (after collapsing the cluster's
storage-owning addresses), or — if multiple — the one whose net-flow vector has the
highest L1-norm. Ties broken by lexicographic address order. **Deterministic.**
- **Step 2: identify mint/burn endpoints.** A transfer with `from == 0x0` is a mint;
with `to == 0x0` is a burn. Standard ERC-1155 `to == address(0xdead)` and other
burner conventions are **not** treated as burns by L4 (they are structurally
`LinearTransfer`); registries that map alternate burn addresses are an L6 cosmetic.
- **Step 3: pattern match in priority order.** Higher-priority patterns subsume lower:
  1. `RoundTrip` (cross-cluster, requires causal lineage)
  2. `ThirdPartyBurnRedemption`
  3. `MintAgainstAsset` / `BurnForAsset`
  4. `BinaryExchange`
  5. `MultiAssetExchange`
  6. `LinearTransfer`
  7. `AmbiguousFlow`
- **Step 4: emit one or more motifs per cluster.** A cluster with a flashloan-funded
inner swap emits both a `RoundTrip` (spanning cluster_i, cluster_j) and a
`BinaryExchange` (in cluster_k between them). Motifs are not mutually exclusive —
they overlap on the same transfers, with the `transfer_refs` of each motif
documented for traceability.

**Determinism.**

- Detector is a pure function of `(Cluster, ExecutionGraph, EnrichedTransferStream)`.
No I/O, no random, no ordering dependence beyond the documented ones.
- Tie-break on actor identity uses lexicographic address order.

**FoT / rebasing handling.**

- L4 detects `MintAgainstAsset` / `BurnForAsset` from log-emitted amounts (the EVM's
truth). If an FoT token causes the actor to receive less than the log says, that is
invisible at L4. L7 reconciles using `balanceOf` deltas if and only if the price
oracle requires it; otherwise L7 uses log amounts. L4 emits `AmbiguousFlow` with
reason `AmountInvariantViolated` only if the cluster has *internally inconsistent*
amounts (e.g., outflow is logged as 100 but inflow at the receiver is 99 — only
visible if both legs are observed in-cluster).

**Delegatecall handling.**

- Counterparty for ERC-20 transfers under delegatecall is `log.address` (the
storage-owning proxy), per the invariant in `execution_timeline_architecture.md`
§3.4. Counterparty for native ETH `value` transfers is the **frame's `to`**, which
is the implementation under delegatecall. L4 normalizes both to the
`storage_owner` field of `EnrichedTransfer`.

### 3.5 L5 — Grammar Composer (intra-tx only)

L5 composes motifs into **grammar matches** — *named structural patterns* — without
inferring intent.

```rust
pub struct GrammarReport {
    pub matches: Vec<GrammarMatch>,
    pub uncovered: Vec<MotifRef>,   // motifs not covered by any match
    pub conflicts: Vec<GrammarConflict>,
}

pub struct GrammarMatch {
    pub pattern: GrammarPattern,
    pub bindings: Vec<MotifRef>,    // ordered, position-indexed by pattern arity
    pub coverage: BTreeSet<MotifRef>,
    pub confidence: Confidence,     // structural confidence only; never economic
}

pub enum GrammarPattern {
    /// Single BinaryExchange.
    SingleSwap,
    /// k consecutive BinaryExchanges where outflow_i == inflow_{i+1}.
    /// Structurally a multi-hop swap; intent (multi-hop user trade vs cyclic arb attempt)
    /// is NOT decided here.
    ChainedSwap { length: u8 },
    /// k consecutive BinaryExchanges whose first inflow asset == last outflow asset.
    /// PURELY structural; profitability/intent are downstream.
    CyclicSwap { length: u8 },
    /// RoundTrip motif whose causal interior contains ≥ 1 other motif.
    /// "Round-trip envelope" — the inside may be anything.
    RoundTripEnvelope { interior_count: u8 },
    /// Pair: MintAgainstAsset (counterparty=C, asset_consumed=X, asset_minted=Y) followed
    /// by BurnForAsset (counterparty=C, asset_burned=Y, asset_received=X). Same actor.
    /// Structurally: position opened then closed against the same counterparty within
    /// the tx. Intent unspecified.
    MintBurnRoundTrip,
    /// MintAgainstAsset and BurnForAsset against the SAME counterparty C but with
    /// DIFFERENT asset pairs (the actor opens one position and closes another at C).
    /// Structurally: two-sided position management at one counterparty.
    PairedMintBurnDistinct,
    /// Two MintAgainstAsset motifs against the same counterparty, same actor: the
    /// actor doubled their position at C. (Structural; "leverage" is not claimed.)
    StackedMint,
    /// ThirdPartyBurnRedemption alone or paired with a BinaryExchange that converts
    /// the redeemed asset.
    ThirdPartyRedemption { with_followup_swap: bool },
    /// Any composition not matching above.
    Composite(Box<CompositionShape>),
    /// No primitives; only LinearTransfer motifs.
    LinearTransferOnly,
}

pub struct CompositionShape {
    pub motif_kinds: Vec<MotifKind>,    // multiset, sorted canonically
    pub causal_topology: CausalTopologyHash,
}

pub struct GrammarConflict {
    pub a: GrammarMatchRef,
    pub b: GrammarMatchRef,
    pub overlap: BTreeSet<MotifRef>,    // motifs claimed by both
    pub kind: ConflictKind,             // Subsumed | Overlap | MutuallyExclusive
}

pub struct Confidence {
    pub value: u32,                     // fixed-point, 0..=10_000 (4-decimal); NEVER float
    pub rationale: ConfidenceRationale, // structural reasons only
}

pub enum ConfidenceRationale {
    ExactStructuralMatch,
    PartialMatch { missing_arity: u8, extra_motifs: u8 },
    EdgeCaseAcknowledged(EdgeCase),
}
```

**Grammar engine.**

L5 is implemented as a **constraint-satisfaction matcher**, not a flat lookup. Each
`GrammarPattern` is encoded as a *predicate* over `&[TopologicalMotif]` plus binding
constraints (e.g. "same actor", "same counterparty", "asset chain coheres"). The
engine emits *every* match (not just the first). Conflicts are reported, never
silently resolved.

**Grammar properties (formal).**

- **Soundness.** If a pattern matches, the binding constraints hold; the engine
produces no false matches given valid L4 input.
- **Completeness.** For every motif sequence that *should* match a pattern, the engine
emits at least one match. Coverage is verified by property tests.
- **Multiplicity.** A motif may belong to multiple matches; the report lists all
matches and all overlaps. The consumer (L6) decides how to merge.
- **No intent.** Pattern names are structural (`ChainedSwap`, `CyclicSwap`,
`RoundTripEnvelope`). There is no `LeverageOpen`, `Liquidation`, `Arbitrage` at L5.

**Why L5 is not L6.**

- L5's job is to *recognize* recurring shapes among motifs; this is mechanical and
protocol-agnostic.
- Mapping shapes → human-meaningful labels is L6, and depends on (a) protocol context
*as cosmetic tag*, (b) economic outcome from L7. That keeps L5 deterministic and
context-free.

### 3.6 L6 — Multi-Dimensional Profile (vector classification)

```rust
pub struct TransactionProfile {
    pub tx_hash: B256,

    /// Multiset of behavior tags. NEVER a single value.
    /// Examples: { Swap, Swap, NetSupplyIncrease, NetDebtIncrease, FlashFunded }.
    pub behaviors: BehaviorMultiset,

    /// Execution structure dimension.
    pub execution: ExecutionClass,

    /// Liquidity-impact dimension (still single-tx; no cross-tx MEV).
    pub liquidity_impact: LiquidityImpactClass,

    /// Complexity, by motif and grammar coverage.
    pub complexity: ComplexityClass,

    /// Cosmetic-only protocol tags (UI). Never participate in classification.
    pub protocol_tags: Vec<ProtocolHint>,

    /// Forensic hash of (motif multiset, grammar match set). Determinism witness.
    pub structural_fingerprint: B256,

    /// Total confidence: minimum across all dimensions, fixed-point [0..10000].
    pub confidence: u32,
}

pub struct BehaviorMultiset {
    /// Sorted by (BehaviorKind, then frequency desc, then count). Canonical form.
    inner: BTreeMap<BehaviorKind, u32>,
}

pub enum BehaviorKind {
    /// L4 BinaryExchange or MultiAssetExchange.
    Swap,
    /// L4 LinearTransfer.
    Transfer,
    /// L4 MintAgainstAsset.
    NetSupplyIncrease,      // structurally: actor added principal, received claim
    /// L4 BurnForAsset (actor-initiated).
    NetSupplyDecrease,
    /// L4 ThirdPartyBurnRedemption.
    ThirdPartyRedemption,
    /// L5 RoundTripEnvelope present.
    FlashFunded,
    /// L5 CyclicSwap present (structural; not "arb").
    CyclicFlow,
    /// L5 ChainedSwap with length >= 2.
    MultiHopSwap,
    /// At least one motif with mint AND counterparty controls minted asset; semantics
    /// kept structural.
    ClaimTokenIssued,
    /// At least one motif with burn AND counterparty controls burned asset.
    ClaimTokenRedeemed,
    /// Cluster touches an address that is an Account-Abstraction EntryPoint
    /// (structural detection: top-level frame is EntryPoint sighash + UserOperation
    /// log). Sighash/event-signature counts as structural here, not protocol identity,
    /// because EIP-4337 EntryPoint is part of the chain spec.
    AccountAbstraction,
    /// Catch-all for unmatched patterns.
    Unclassified,
}

pub enum ExecutionClass {
    /// One cluster, one motif, one actor.
    AtomicSingleStep,
    /// Many motifs, all initiated by one EOA top-level call.
    MultiStepDirect,
    /// EOA → router → many sub-frames; aggregator topology (router with N counterparties).
    AggregatedRouter,
    /// EOA wraps another EOA's tx via account-abstraction EntryPoint.
    AccountAbstracted,
    /// Top-level sender is a contract (smart-contract-wallet, multisig).
    ContractInitiated,
}

pub enum LiquidityImpactClass {
    /// No mint/burn motifs, only swaps and transfers.
    None,
    /// MintAgainstAsset where minted asset is an LP/share token (heuristic via L4 motif
    /// shape; never via protocol identity).
    AddsLiquidity,
    /// BurnForAsset where burned asset is an LP/share token.
    RemovesLiquidity,
    /// RoundTripEnvelope whose interior is a MintAgainstAsset + BurnForAsset on the
    /// same counterparty / same shares — temporary injection (single-tx structurally
    /// equivalent to JIT, but we make NO claim about MEV intent).
    TemporaryInjection,
    /// Mixed motifs across multiple counterparties — neutral overall.
    NeutralShift,
}

pub enum ComplexityClass {
    Simple,           // exactly 1 motif (other than LinearTransfer dust)
    Moderate,         // 2-3 motifs
    Complex,          // 4-10 motifs
    HighlyEntangled,  // > 10 motifs OR L5 reports >= 1 GrammarConflict
}
```

**Mapping rules (deterministic).**

L6 is a pure function of `(GrammarReport, Vec<TopologicalMotif>, Option<&EconomicSummary>, ProtocolHints)`.

- `BehaviorMultiset` is derived from motif kinds and grammar matches by a fixed
rule table, given below.
- `ExecutionClass` is derived from L1 frame structure (top-level call's `to` address
type — EOA, router-shaped, EntryPoint, contract-wallet). Heuristics here are
documented and structural, not protocol-id-based.
- `LiquidityImpactClass` requires "minted asset is an LP/share token" — this is
a **structural** property: counterparty controls the minted asset *and* the actor
could re-burn that asset back at the same counterparty for an asset of the same
kind as the consumed asset (i.e., the round-trippability under MintBurnRoundTrip
pattern). The check is performed by inspecting the transfer history *within the
same tx* and the L5 patterns; the engine does not consult external state to verify
share-token-ness. (If unverifiable in-tx, default to `NeutralShift`.)
- `protocol_tags` is **only** populated via `ProtocolHints::for_cosmetic_tags()`, and
those values **never** flow into any other field of `TransactionProfile`. Compile-time
enforced.

**Mapping table (fixed):**


| Motif / Pattern                          | Adds to `behaviors`                         |
| ---------------------------------------- | ------------------------------------------- |
| `BinaryExchange`                         | `Swap`                                      |
| `MultiAssetExchange`                     | `Swap`                                      |
| `LinearTransfer` (non-dust)              | `Transfer`                                  |
| `MintAgainstAsset`                       | `NetSupplyIncrease`, `ClaimTokenIssued`     |
| `BurnForAsset`                           | `NetSupplyDecrease`, `ClaimTokenRedeemed`   |
| `ThirdPartyBurnRedemption`               | `ThirdPartyRedemption`                      |
| `RoundTrip` (delta ≤ 0 from actor's POV) | `FlashFunded`                               |
| `RoundTrip` (delta > 0 from actor's POV) | `FlashFunded` (no profit claim — that's L7) |
| `ChainedSwap { length >= 2 }` (L5)       | `MultiHopSwap`                              |
| `CyclicSwap` (L5)                        | `CyclicFlow`                                |
| `AmbiguousFlow`                          | `Unclassified`                              |


The user gets a **multiset** of these. A complex tx might emit
`{ Swap×2, FlashFunded×1, NetSupplyIncrease×2, NetDebtIncrease×1, MultiHopSwap×1 }`
*simultaneously*. No collapse.

### 3.7 L7 — Economic Attribution (transaction-local)

```rust
pub struct EconomicSummary {
    /// Per-actor net delta in nominal token units.
    pub actor_deltas: BTreeMap<Address, BTreeMap<AssetId, I256>>,

    /// Gas paid; mapped to actor (sender by default; AA paymaster if EntryPoint detected).
    pub gas_attribution: GasAttribution,

    /// Optional USD valuation. Present iff a price oracle was supplied.
    pub usd_valuation: Option<UsdValuation>,

    /// Audit trail.
    pub trace_back: Vec<TransferRef>,
}

pub struct UsdValuation {
    pub oracle_id: OracleId,
    pub oracle_version: u64,                   // pinned for determinism
    pub block_number: u64,
    pub per_actor_pnl_usd: BTreeMap<Address, I256>,        // 1e8 fixed-point
    pub balance_check: BalanceCheck,
}

pub struct BalanceCheck {
    /// Σ(usd deltas across all actors) + Σ(gas + protocol_fees) USD-valued.
    /// Must be |residual| <= tolerance.
    pub residual_usd_e8: I256,
    pub tolerance_e8: I256,
    pub status: BalanceStatus,                 // Ok | OutOfTolerance
}
```

**Invariants.**

- **No floats.** All USD values are fixed-point (`i128` at 1e8). Price oracles return
fixed-point quotes versioned by block.
- **Determinism.** Same `(L1, L4, oracle_id, oracle_version, block_number)` →
byte-identical `EconomicSummary`.
- **Conservation.** `Σ(per_actor_pnl_usd) + Σ(gas_usd_e8) + Σ(protocol_fee_usd_e8) ≈ 0`
with explicit `tolerance_e8`. If residual > tolerance, `BalanceStatus::OutOfTolerance`
is set; the consumer decides whether to accept.
- **Transaction-locality.** No cross-tx cost basis. Realized PnL is the within-tx net
delta valued at one block's prices.

---

## 4. Formal Invariants

### 4.1 L1 invariants

- **(I1.1) Completeness.** Every transfer in the EVM execution appears exactly once
in `TransferStream`.
- **(I1.2) Frame correspondence.** For every transfer, `frame_index` is in bounds and
the frame is part of the call tree.
- **(I1.3) Receipt agreement.** `Σ log-derived transfers grouped by log_index` is a
bijection with `receipt.logs`.

### 4.2 L2 invariants

- **(I2.1) Hint opacity.** `ProtocolHints` exposes no public accessor that returns
`Vec<ProtocolHint>` to anything other than L6. Compile-time enforced.
- **(I2.2) Confidence range.** Every `ProtocolHint.confidence ∈ [0.0, 1.0]`; if the
source registry returns out-of-range, the value is clamped and the event logged.
- **(I2.3) No protocol identity in structural fields.** `sighash` and
`event_signature` are present but do not carry `ProtocolKind`.

### 4.3 L3 invariants

- **(I3.1) Partition.** Every `TransferRef` belongs to exactly one cluster.
- **(I3.2) Frame contiguity.** Every cluster's `frame_span` is a contiguous range of
frame indices.
- **(I3.3) Causal acyclicity.** `ExecutionGraph.edges` is a DAG (no cycles). Verified
by topological sort.
- **(I3.4) Edge totality.** For every `AssetHandoff` edge `(c_i → c_j, asset, via)`,
there exists a transfer in `c_i` of `asset` to `via` and a transfer in `c_j` of
`asset` from `via`.
- **(I3.5) Determinism.** Same input → byte-identical `ExecutionGraph`.

### 4.4 L4 invariants

- **(I4.1) Structural derivation.** No motif detector reads `ProtocolHints` (compile-
time enforced via opaque type). No motif detector reads `block_number`,
`tx_index_in_block`, prior tx, oracle state, prices.
- **(I4.2) Coverage.** Every cluster contributes at least one motif (possibly
`AmbiguousFlow`).
- **(I4.3) Determinism.** Same `ExecutionGraph` → byte-identical motif vector.
- **(I4.4) Topology fingerprint stability.** `AmbiguousFlow.signature.hash` is stable
under cluster reordering.
- **(I4.5) Counterparty coherence.** For `BinaryExchange`, `MintAgainstAsset`,
`BurnForAsset`, every transfer in the cluster involving the actor has the same
counterparty (after delegatecall projection).
- **(I4.6) Causal consistency for `RoundTrip`.** The two clusters of a `RoundTrip`
are connected via a path of `FrameContains` and/or `AssetHandoff` edges in the DAG.

### 4.5 L5 invariants

- **(I5.1) Single-transaction scope.** `GrammarReport` is a function of one tx's
motifs only; no `block_number`, no other tx, no time.
- **(I5.2) Soundness.** Every `GrammarMatch` satisfies its pattern's binding
constraints.
- **(I5.3) Non-collapsing.** A multi-intent tx produces a `GrammarReport` with
multiple `GrammarMatch` entries; the matcher does NOT pick "the best one" and
discard others.
- **(I5.4) Coverage report.** `uncovered` lists every motif not bound in any match.
Sum of bound + uncovered = total motifs.
- **(I5.5) No intent in pattern names.** All `GrammarPattern` variants have
structural names; lint-enforced via a CI check listing forbidden words
(`Liquidation`, `Leverage`, `Arbitrage`, `Repay`, `Deposit`, `Withdraw`).
- **(I5.6) Determinism.** Same motifs → byte-identical `GrammarReport`.

### 4.6 L6 invariants

- **(I6.1) Vector output.** `TransactionProfile.behaviors` is a multiset; no field
reduces to a single label.
- **(I6.2) Cosmetic isolation.** `protocol_tags` does not appear in any input to any
classifier function. Compile-time enforced by feeding `ProtocolHints` to L6 only
via `for_cosmetic_tags()`.
- **(I6.3) Determinism.** Same `(L4 motifs, L5 report, L7 summary, hints)` →
byte-identical `TransactionProfile`.
- **(I6.4) Confidence monotonicity.** Profile confidence ≤ minimum component
confidence.

### 4.7 L7 invariants

- **(I7.1) Fixed-point arithmetic.** No `f32`/`f64` in any value path. All USD values
are `i128` at 1e8.
- **(I7.2) Conservation.** `Σ per_actor_pnl_usd + Σ gas_usd + Σ protocol_fee_usd ≈ 0`
with explicit tolerance; status is reported, not silently truncated.
- **(I7.3) Determinism.** Same `(L1, L4, oracle_id, oracle_version, block_number)` →
byte-identical `EconomicSummary`.
- **(I7.4) Transaction locality.** No cross-tx state, no cost basis from prior tx.

### 4.8 End-to-end traceability

- **(I8.1) L6 → L1.** Every `BehaviorKind` instance in `TransactionProfile` has a
derivation chain `BehaviorKind ← TopologicalMotif ← Cluster ← TransferRef ← L1`.
The chain is materialized in `TransactionProfile.structural_fingerprint`'s
preimage and is reproducible offline.

---

## 5. Failure Mode Map


| #   | Scenario                                     | Old design fails because                                                   | Corrected rule                                                                                                                                                                  |
| --- | -------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Forked Uniswap clone, no registry entry      | L4 falls back on `EventSignature` hint as tie-breaker                      | L4 receives `ProtocolHints` as opaque type; no public accessor; topology-only detection                                                                                         |
| 2   | Aggregator routes through 5 pools            | `MultiHopSwap` matches only 2-leg patterns                                 | `ChainedSwap { length: u8 }` parameterized; matcher emits all matches; no collapse                                                                                              |
| 3   | Flashloan-and-act collapses to one frame     | `FlashFlow` requires two clusters with shared actor                        | `RoundTrip` is detected via causal-path edge (`AssetHandoff`); same- or cross-cluster                                                                                           |
| 4   | FoT token swap                               | `detect_asset_exchange` requires `inbound.difference == 1`                 | `BinaryExchange` defined on counterparty + asset distinction; amount conservation NOT required                                                                                  |
| 5   | Re-entrant ERC-777 hook                      | Cluster boundary collapses re-entrant frames                               | Clustering uses `trace_path_prefix`, not `execution_caller` only                                                                                                                |
| 6   | Delegatecall proxy                           | `pool: Address = log.address` differs from impl                            | Counterparty = `storage_owner` (proxy under delegatecall); documented invariant                                                                                                 |
| 7   | Multi-asset Curve add_liquidity              | No primitive shape for N→M                                                 | `MultiAssetExchange { inflows, outflows }` motif                                                                                                                                |
| 8   | Vault `harvest()` reinvest                   | No primitive for "X in, more shares out, no asset out"                     | Two motifs: an `AssetHandoff` chain into a `MintAgainstAsset` against the vault                                                                                                 |
| 9   | Liquidation via flash loan                   | `LeverageOpen` pattern matches by accident                                 | L4 emits `RoundTrip + ThirdPartyBurnRedemption + BinaryExchange`; L5 emits `RoundTripEnvelope { ThirdPartyRedemption }`; L6 emits `{ FlashFunded, ThirdPartyRedemption, Swap }` |
| 10  | Hedged round-trip A→B→A with no profit       | `CyclicArbitrage` claims profit                                            | L5 emits `CyclicSwap` (structural); L7 computes `Δ(actor, A) ≈ 0`; L6 lists `CyclicFlow` with no profit claim                                                                   |
| 11  | EIP-4337 UserOperation                       | Top-level sender is bundler EOA, not user                                  | L6 detects `AccountAbstraction` from EntryPoint structural fingerprint; gas attribution to paymaster                                                                            |
| 12  | Diamond proxy (multiple facets)              | Each delegatecall to a different facet looks like a different counterparty | Counterparty = `storage_owner`; all facet calls share the proxy address                                                                                                         |
| 13  | Flashloan inside flashloan (nested)          | One `FlashFlow` only                                                       | L4 emits multiple `RoundTrip` motifs; L5 emits nested `RoundTripEnvelope` matches                                                                                               |
| 14  | Multi-intent atomic tx (5 different actions) | L5 has no rule, falls to `Unclassified`                                    | L4 motifs are emitted regardless; L5 emits per-pattern matches; L6 multiset includes all                                                                                        |
| 15  | Reverted sub-call inside successful parent   | Some logs missing; balance equations off                                   | Geth strips reverted-frame logs (already correct in L1); L4's no-amount-conservation rule prevents false negatives                                                              |
| 16  | Adversarial topology (deliberate mimicry)    | Hint-based classifier can be fooled                                        | Hints are isolated; topology is the only authority. Adversary cannot fake topology — it IS the truth.                                                                           |


---

## 6. Implementation Skeleton (Rust)

```text
src/
├── reconstruction/                # L1 + L2 substrate (existing — sealed)
│   ├── attribution/               # Geth callTracer+withLog → AttributedTransaction
│   ├── movements/                 # canonical transfers
│   └── ...
│
├── enrichment/                    # L2 — signal enrichment, opaque hint container
│   ├── mod.rs
│   ├── enriched_transfer.rs       # EnrichedTransfer
│   └── hints.rs                   # ProtocolHints (private inner; cosmetic-only accessor)
│
├── execution_graph/               # L3 — clusters + causal edges
│   ├── mod.rs
│   ├── cluster.rs
│   ├── causal.rs                  # AssetHandoff, FrameContains
│   └── partition.rs               # deterministic clustering algorithm
│
├── motifs/                        # L4 — topological motifs
│   ├── mod.rs
│   ├── types.rs                   # TopologicalMotif, AmbiguityReason, TopologySignature
│   ├── detect.rs                  # detect_motif (pure function)
│   ├── counterparty.rs            # storage_owner projection
│   └── tests/
│
├── grammar/                       # L5 — composition grammar
│   ├── mod.rs
│   ├── pattern.rs                 # GrammarPattern, predicates
│   ├── matcher.rs                 # constraint-satisfaction engine
│   ├── conflict.rs                # GrammarConflict reporting
│   └── tests/
│
├── profile/                       # L6 — multi-dimensional classification
│   ├── mod.rs
│   ├── behavior.rs                # BehaviorKind, multiset
│   ├── execution_class.rs
│   ├── liquidity_impact.rs
│   ├── complexity.rs
│   ├── fingerprint.rs             # structural_fingerprint hashing
│   └── tests/
│
├── economics/                     # L7 — PnL, prices, gas
│   ├── mod.rs
│   ├── deltas.rs
│   ├── gas.rs                     # AA-aware gas attribution
│   ├── price_oracle.rs            # OracleId + version pinning
│   └── tests/
│
└── pipeline/                      # orchestration
    └── mod.rs                     # process_transaction(tx_hash) -> TransactionProfile
```

**Key compile-time guarantees:**

```rust
// enrichment/hints.rs
pub struct ProtocolHints { inner: Vec<ProtocolHint> }
impl ProtocolHints {
    pub(crate) fn new(hints: Vec<ProtocolHint>) -> Self { Self { inner: hints } }
    /// L6 ONLY. The function name is the contract.
    pub fn for_cosmetic_tags(&self) -> &[ProtocolHint] { &self.inner }
}
// No other accessor exists. L3/L4/L5 cannot inspect hints.
```

```rust
// motifs/detect.rs
/// Pure function. Inputs: structural only.
pub fn detect_motifs(
    graph: &ExecutionGraph,
    transfers: &[EnrichedTransfer],
    // NOTE: ProtocolHints intentionally NOT in signature.
) -> Vec<TopologicalMotif> { ... }
```

```rust
// grammar/matcher.rs
pub fn run_grammar(
    motifs: &[TopologicalMotif],
    // NOTE: no hints, no prices, no block context.
) -> GrammarReport { ... }
```

```rust
// profile/mod.rs
pub fn classify(
    motifs: &[TopologicalMotif],
    grammar: &GrammarReport,
    economics: Option<&EconomicSummary>,   // optional read-only
    hints: &ProtocolHints,                  // for cosmetic tags only
) -> TransactionProfile { ... }
```

**CI lint (mandatory):**

- A custom lint forbids the words `Liquidation`, `Leverage`, `Arbitrage`, `Repay`,
`Deposit`, `Withdraw`, `Sandwich`, `Backrun`, `JIT`, `Bundle`, `MEV` in the
identifiers of `motifs/`, `execution_graph/`, and `grammar/` modules. They are
permitted in `profile/` strictly as `BehaviorKind` variants documented as
multiset-emitted.

---

## 7. Strict Rules (codified)

The following are the project-level non-negotiables. CI enforces what it can; code
review enforces the rest.

1. **No block-level reasoning.** No layer reads `block_number` for classification.
  `block_number` is permitted in L7 only as the price-oracle pin.
2. **No cross-transaction reasoning.** Every analytical layer is a function of one
  tx's data. Removed: sandwich, JIT, backrun, bundle, multi-tx MEV.
3. **No protocol identity as classifier authority.** `ProtocolHints` is opaque to
  L3/L4/L5 by type. L6 uses it only for cosmetic tags via the named function.
4. **No intent inference at L4 or L5.** Names are structural; CI lint enforces.
5. **No collapse.** A multi-intent tx produces a multiset profile; the engine never
  picks "the best label".
6. **No floats in value paths.** Fixed-point everywhere; `i128` at 1e8 for USD.
7. **No silent fallback.** `AmbiguousFlow` is recorded with `signature.hash` and
  `reason`; `BalanceCheck::OutOfTolerance` is reported, not hidden.
8. **Determinism end-to-end.** Same input → byte-identical output. Verified by
  property tests across permutations.
9. **Compile-time enforcement preferred.** Wherever an invariant can be lifted into
  the type system, it is.

---

## 8. Migration from `direction_correct_but_wrong_architecture.md`

**Phase 1 — Type-system fortification (1 week).**

- Wrap `Vec<ProtocolHint>` in `ProtocolHints`. Remove all public accessors except
`for_cosmetic_tags()`. Compile errors will surface every prior leak.
- Move `MevClass` out of `TransactionProfile`. Delete `BundleStrategy` types.
- Delete `l5_5_bundle/` module.

**Phase 2 — L4 motif rewrite (2 weeks).**

- Rename existing primitives to topological motifs per §3.4.
- Implement `RoundTrip` with signed `delta` (replaces `FlashFlow`).
- Implement `ThirdPartyBurnRedemption` (replaces `DebtRetirement`).
- Implement `MultiAssetExchange` (new).
- Implement `AmbiguousFlow` with `TopologySignature` hash (replaces opaque
`Unclassified`).
- Property-test: forked-protocol topologies produce the same motifs as canonical ones.

**Phase 3 — L5 grammar engine (2 weeks).**

- Replace flat lookup with constraint-satisfaction matcher.
- Add `ChainedSwap`, `CyclicSwap`, `RoundTripEnvelope`, `MintBurnRoundTrip`,
`PairedMintBurnDistinct`, `StackedMint`, `ThirdPartyRedemption`, `Composite`.
- CI lint: forbid intent words in `grammar/`.
- Property-test: multi-intent fixture (flashloan + swap + borrow + repay + deposit)
produces 5+ matches.

**Phase 4 — L6 vector profile (1 week).**

- Replace `BehaviorClass` enum with `BehaviorMultiset`.
- Remove `MevClass` (cross-tx field). MEV-flavored single-tx structures (cyclic,
flash) emerge naturally as `CyclicFlow` and `FlashFunded` behaviors.
- Wire cosmetic tags through `ProtocolHints::for_cosmetic_tags()`.

**Phase 5 — L7 fixed-point and oracle pinning (1 week).**

- Replace `f64 pnl_usd` with `i128 pnl_usd_e8`.
- Add `OracleId + oracle_version + block_number` triple.
- Implement `BalanceCheck` with explicit tolerance.

**Phase 6 — invariants + property tests (continuous).**

- Encode every invariant from §4 as a property test.
- Replay live traces from `tests/live_integration.rs` against the new pipeline and
diff multiset profiles.

---

## 9. What this architecture gives up (deliberately)

- **No cross-tx MEV detection.** Sandwich/JIT/backrun/bundle analysis is a separate
subsystem if we ever build it; not a layer of this engine.
- **No semantic naming at L4/L5.** Users who want "this is a liquidation" must combine
`BehaviorKind::ThirdPartyRedemption` with cosmetic protocol tags at the UI layer.
- **No state-aware classification.** "Profitable arbitrage" is a downstream conclusion
from `CyclicFlow + Δ(actor) > 0 USD` at the UI layer; the engine itself emits only
the structural and economic primitives.
- **No protocol-specific reasoning.** A new lending protocol needs **zero** code
changes to be classified correctly: `MintAgainstAsset` and `BurnForAsset` motifs
are protocol-agnostic.

This is the price of correctness, MEV-resilience, and zero-touch protocol coverage.

---

**Bottom line.** L1 is sealed truth. L2 is opaque-by-type evidence. L3 is structure.
L4 is topology, full stop. L5 is grammar over topology, full stop. L6 is a vector,
never a label. L7 is the only place external prices enter, and they enter
deterministically. Every transaction is decomposed; nothing is collapsed; nothing is
guessed.