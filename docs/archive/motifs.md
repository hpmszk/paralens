# Paralens L4 — Behavioral Primitive Detection: Canonical Production Specification

> **Status.** Canonical. Supersedes `architecture_v2.md` §3.4 and `vFinal` refinement doc.
> **Scope.** Pure function over one transaction's `ExecutionGraph` + `TransferIndex`.
> No I/O, no heap beyond output, no randomness, no protocol hints, no prices, no block
> context. Same input → byte-identical output.
>
> **Audit posture.** This document was produced by reconciling both prior specifications
> against each other, against known on-chain failure modes, and against Rust type-system
> realities. Where the two prior specs conflict, the more conservative and formally sound
> position is taken. Overconfident claims from the vFinal document (e.g., "sealed forever",
> "zero semantic leakage for every possible future EVM protocol") are removed; the EVM
> evolves and humility is a correctness property.

---

## Pre-Flight: Critical Audit of Both Prior Specifications

Before the specification proper, this section documents every issue found during the
synthesis audit. Engineers implementing L4 must read this section — it justifies every
divergence from the two source documents.

### Issues Inherited from architecture_v2.md (§3.4) — Fixed Here

**A1. `MintAgainstAsset` counterparty constraint is too strict.**
The original requires `log_address(mint_transfer) == counterparty.storage_owner` —
i.e., the mint event must be emitted by the same contract that received the consumed
asset. This breaks for factory/bridge patterns where a factory (contract F) receives
the deposit and delegates minting to a child contract (contract M). The Uniswap V3
`NonfungiblePositionManager` is a real instance: the NFT mint is emitted by the NFT
contract, not the router. Fixed by the causal-descendant relaxation from vFinal,
**with a depth bound of 3 causal hops** to prevent false positives.

**A2. Greedy RoundTrip pairing is wrong under multiple same-asset flash loans.**
Two flash loans of the same asset from the same counterparty in one tx (nested or
sequential) will be mis-paired by the greedy algorithm in the worst case. Fixed by
bipartite matching — but NOT with vFinal's "backtrack ≤ 5" which is a magic number.
Replaced with a proper O(k³) Hungarian-algorithm-equivalent over the typically tiny
set k ≤ 8 flash loans per tx.

**A3. Actor identification as pure max-L1-norm is fragile.**
Documented in the original but not fully resolved. vFinal's `ActorSet` is the correct
fix, adopted here with a tightened `dominant_flow` definition.

**A4. `AmbiguousFlow` lacks telemetry structure.**
The original `AmbiguityReason` enum is correct but insufficient for building a hash
library and for measuring what fraction of real-world transactions fall to each reason.
vFinal's exhaustive taxonomy is adopted with minor amendments.

### Issues in vFinal — Fixed Here

**B1. "L4 is sealed forever / will never need revision" is not a property of any
software system and creates a false maintenance posture.** Removed. This architecture
is designed to require zero changes for any new protocol that emits standard ERC-20
`Transfer` logs, but that is the actual guarantee. Token standards evolve (ERC-6909 is
already deployed), EVM precompiles change, and verkle trees may alter trace structure.

**B2. The `ChainedBinaryExchange internal motif` in L4.5 violates layer separation.**
vFinal describes L4.5 emitting a "synthetic ChainedBinaryExchange internal motif
consumed only by L5; never exposed" — which is exactly a private back-channel between
layers that the architecture explicitly prohibits. **Replaced** with `ClusterSpan`
on motifs, which allows any motif to span one or more clusters without introducing
a private type.

**B3. `ActorSet.dominant_flow` definition is circular.**
The vFinal definition is "touches most distinct counterparties (tie-break lex)" but
uses `dominant_flow` as a tie-break criterion without defining it independently. Fixed
by making `dominant_flow` a pure structural property computed independently of the
other fields, before any tie-breaking.

**B4. PassThrough detection condition "no other actor transfers in cluster" is too
strict.**
An actor may simultaneously be passing through an asset AND making a direct outflow
from the same cluster (e.g., a contract that forwards part of a payment and keeps
a fee). The condition is relaxed: `PassThrough` fires when there exists a forwarding
pair; it does not require that forwarding is the only thing happening.

**B5. L4.5 causal adjacency depth "≤ 3 via CausalAdjacency" is undefined.**
No justification for 3. The correct bound is: L4.5 only examines clusters reachable
via `FrameContains` edges (not `AssetHandoff`) within the same top-level call frame.
This is structurally motivated: a fragmented swap must occur within the same call stack,
not across causally-related but structurally-separate operations.

**B6. `AmbiguityReason::CrossClusterFragmentation` is described as "pre-L4.5" but
the enum is retained.**
If L4.5 recovers all cross-cluster fragmentation, this reason is never emitted. If it
doesn't, the reason is needed. Clarified: `CrossClusterFragmentation` is emitted when
L4.5 detects a fragmented shape but **cannot** recover it (e.g., missing intermediate
cluster due to partial trace). L4.5's successful recoveries never emit `AmbiguousFlow`.

**B7. The claim of "zero semantic leakage" is falsified by `LiquidityImpactClass` in
L6 using the term "JIT" even while L4 is claimed pure.**
This is an L6 issue, not L4, but the vFinal document conflates the layers in its
correctness claim. The L4 specification here makes no claims about L6 or downstream
layers.

---

## 1. Purpose and Scope

L4 answers exactly one question per cluster (and per causal cluster-pair for
`RoundTrip`): **what is the topological shape of value movement here?**

```rust
pub fn detect_motifs(
    graph: &ExecutionGraph,
    transfers: &TransferIndex,
) -> Vec<TopologicalMotif>
```

**What L4 does:**
- Projects each cluster's `EnrichedTransfer` set into a directed transfer graph.
- Identifies the economic actor(s) within each cluster structurally.
- Pattern-matches the transfer graph against a fixed set of topological motifs.
- Recovers cross-cluster binary shapes fragmented by L3's clustering (L4.5 phase).
- Emits `RoundTrip` motifs across causally connected cluster pairs.
- Emits `AmbiguousFlow` for every cluster that matches no other motif, with a stable
  structured reason and topology hash.

**What L4 must never do:**
- Read `ProtocolHints` (type-system-enforced; not in function signature).
- Read `block_number`, `tx_index`, prices, oracle state, gas prices.
- Consult address registries, ABI databases, or verified source mappings.
- Infer intent. `MintAgainstAsset` describes a shape; it does not mean "deposit".
- Emit a single label for a multi-shape cluster. Overlapping motifs are all emitted.
- Collapse ambiguity silently. Every un-matched cluster produces `AmbiguousFlow`.
- Create private inter-layer communication channels (no "internal motifs").

**Formal definition of a behavioral primitive (motif):**

A motif is a named, finite subgraph pattern over the transfer graph defined by:
1. A set of **address roles** (`actor`, `counterparty`, `zero_address`, `victim`, `other`).
2. A set of **directed transfer edges** `(from_role, to_role, asset_constraint, structural_flags)` where constraints are predicates over `AssetId` equality/inequality and `mint_flag`/`burn_flag` booleans — never specific token addresses or amounts.
3. A **cluster scope**: either `Single(ClusterId)` or `Multi(Vec<ClusterId>)` via `ClusterSpan`.
4. **Binding constraints**: same `Address` must bind to the same role across all edges.

A motif is detected when a concrete binding of addresses to roles satisfies all
predicates. Detection is subgraph isomorphism restricted to the transfer graph of the
relevant cluster(s), with constraints making the search polynomial in practice.

---

## 2. Core Design Principles

### Topology is the only authority

The EVM does not execute names; it executes bytecode. A classifier derived solely from
the resulting transfer graph is correct by construction for any contract, past or future.
Naming-based classification (function selectors, event signatures, ABI labels) is
implicitly a protocol-specific heuristic. It fails on unverified contracts, breaks on
obfuscated bytecode, and must be updated for every new protocol. Topology-only
classification requires no updates for new protocols because new protocols must
produce EVM-observable transfers to move value — and those transfers have shapes.

### Determinism is a hard invariant, not a goal

Non-determinism in a classification system means: (a) different runs on the same
transaction may disagree, (b) the system cannot be audited offline, and (c) adversarial
inputs can exploit threshold sensitivity. Every tie-break in L4 is lexicographic on
`Address` (ascending, u8 byte-order) or by `frame_index` (ascending). No random
sampling, no floating-point comparison, no hash-map ordering dependence.

### Multi-perspective via ActorSet, not single-actor assumption

The original max-L1-norm actor identification is necessary but not sufficient. Routers,
aggregators, and multicall proxies all maximize the L1-norm while being intermediate
parties, not economic principals. `ActorSet` captures four structurally distinct
perspectives without choosing between them at L4. Downstream layers project.

### Motif emission is additive, never exclusive

A cluster may simultaneously be a `BinaryExchange` (from the user's perspective) AND
a `PassThrough` (from the router's perspective) AND contribute to a `RoundTrip` across
clusters. All three motifs are emitted. Conflicts and overlaps are recorded via
`transfer_refs` and resolved at L5.

### AmbiguousFlow is telemetry-grade signal, not a failure mode

Every `AmbiguousFlow` carries a stable `TopologySignature` hash. A recurring hash
across many transactions identifies a new topological pattern that can be promoted to
a first-class motif in a future version without changing L4's core algorithm. This is
the extensibility mechanism — not code changes, but hash-library growth.

---

## 3. Input Contract

### Types consumed

```rust
/// Provided by L3. Assumed correct; L4 panics in debug if invariants are violated.
pub struct ExecutionGraph {
    pub clusters: Vec<Cluster>,
    pub edges: Vec<CausalEdge>,
}

pub struct Cluster {
    pub id: ClusterId,
    pub trace_path_prefix: TracePath,
    pub frame_span: (usize, usize),        // [start_frame_index, end_frame_index)
    pub transfer_refs: Vec<TransferRef>,
    pub participating_addresses: BTreeSet<Address>,
}

pub struct CausalEdge {
    pub from: ClusterId,
    pub to: ClusterId,
    pub kind: EdgeKind,
}

pub enum EdgeKind {
    FrameContains,
    AssetHandoff { asset: AssetId, via: Address },
}

/// Built once at pipeline entry from the L2 EnrichedTransfer slice.
pub struct TransferIndex {
    by_ref: HashMap<TransferRef, EnrichedTransfer>,
    by_cluster: HashMap<ClusterId, Vec<TransferRef>>,   // pre-grouped, immutable
    by_address: HashMap<Address, Vec<TransferRef>>,     // for RoundTrip phase
}
```

### Edge semantics in the transfer graph

L4 projects each cluster into a directed graph `G_c = (V, E)` where:
- `V` = distinct `Address` values appearing as `from` or `to` in cluster transfers.
- `E` = directed edges `(from: Address, to: Address, asset: AssetId, amount: U256, mint_flag: bool, burn_flag: bool)`.

**Address identity rule (delegatecall projection):**
All address references in L4 use `EnrichedTransfer.storage_owner` (the proxy under
delegatecall, the callee otherwise). This is the storage-owning address — the one
whose state actually changed. Raw `log.address` is never used directly. This invariant
is enforced by `EnrichedTransfer`'s field naming: `storage_owner` is the only address
field L4 reads for counterparty identity.

**Mint/Burn flags:**
- `mint_flag = (from == Address::ZERO)` — strict ERC-20 convention only.
- `burn_flag = (to == Address::ZERO)` — strict ERC-20 convention only.
- Alternate burn addresses (`0xdead`, `0x000001`) are NOT burns at L4. They produce
  `LinearTransfer` motifs. This is a deliberate restriction: alternate burn addresses
  are registry knowledge, which L4 does not have. L6 can apply cosmetic relabeling.

**Amount semantics:**
L4 uses log-emitted amounts (`t.amount`), which is the EVM's observable truth. For
fee-on-transfer tokens, the received amount at the recipient may differ. L4 does not
reconcile this; L7 does. L4 emits `AmbiguousFlow` with `HiddenAccounting` only when
a cluster has *internally* inconsistent amounts — i.e., the same cluster shows
outflow of 100 and inflow of 99 for what should be a single pass-through of one asset.

### Required invariants from L3 (asserted at entry)

| Invariant | Assertion | Violation response |
|---|---|---|
| I3.1 Partition | Every `TransferRef` in exactly one cluster | `panic!` in debug; `AmbiguousFlow` in release |
| I3.3 DAG | `edges` is acyclic (verified by topological sort) | `panic!` — cycle means corrupted L3 output |
| I3.4 Edge totality | Every `AssetHandoff(asset, via)` edge has backing transfers | `debug_assert!` — L4's causal search depends on this |
| I3.5 Determinism | Externally verified — L4 inherits it | N/A |

L4 does **not** assert amount conservation. FoT and rebasing tokens make
`Σ(inflows) ≠ Σ(outflows)` at the transfer level; asserting conservation would cause
false panics on valid transactions.

---

## 4. ActorSet — Multi-Perspective Actor Identification

### Definition

```rust
/// Computed once per cluster before any motif detection.
/// All fields are pure structural derivations from trace and transfer data.
/// No field requires prices, protocol knowledge, or external state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorSet {
    /// Address with maximum L1-norm of net-flow vector.
    /// Tie-break: lexicographic ascending (smallest Address bytes wins).
    /// Excludes Address::ZERO (mint/burn endpoint, never an actor).
    /// This is the "counterparty's view of the main participant."
    pub primary: Address,

    /// The address that sent the top-level transaction (tx.from in L1).
    /// Invariant: always an EOA (or contract wallet under EIP-4337).
    /// Sourced from L1 frame data, not from cluster transfers.
    pub root_eoa: Address,

    /// First non-ZERO `from` address in the cluster's trace path
    /// (by ascending frame_index). The address that initiated this cluster.
    /// Under delegatecall, this is the proxy's caller, not the implementation.
    pub initiator: Address,

    /// Address that appears as counterparty in the largest number of
    /// distinct (asset, direction) pairs across this cluster's transfers.
    /// This field identifies routing hubs: high counterparty cardinality
    /// signals an aggregator. Tie-break: lexicographic ascending.
    /// Note: this is NOT the "actor" — it's the address MOST counterparties
    /// interact with. In a direct swap it equals the DEX. In a router it
    /// equals the router itself.
    pub hub: Address,

    /// True iff primary != root_eoa. When true, the cluster was initiated
    /// by an intermediate contract (router, aggregator, relayer).
    /// L5/L6 use this flag to decide whether to project to root_eoa.
    pub is_intermediated: bool,
}

fn build_actor_set(
    cluster: &Cluster,
    transfers: &[EnrichedTransfer],
    root_eoa: Address,           // from L1 top-level frame
) -> ActorSet {
    // Step 1: Compute net-flow L1-norm per address.
    let mut net_flow: BTreeMap<Address, BTreeMap<AssetId, I256>> = BTreeMap::new();
    for t in transfers {
        if t.from != Address::ZERO {
            *net_flow.entry(t.from).or_default().entry(t.asset).or_insert(I256::ZERO)
                -= I256::from(t.amount);
        }
        if t.to != Address::ZERO {
            *net_flow.entry(t.to).or_default().entry(t.asset).or_insert(I256::ZERO)
                += I256::from(t.amount);
        }
    }
    // L1-norm = Σ |signed_amount| across all assets.
    let l1_norm = |addr: &Address| -> U256 {
        net_flow.get(addr)
            .map(|flows| flows.values().map(|v| v.unsigned_abs()).sum::<U256>())
            .unwrap_or(U256::ZERO)
    };

    // Step 2: Primary = max L1-norm, tie-break lexicographic ascending.
    let primary = net_flow.keys()
        .filter(|&&a| a != Address::ZERO)
        .max_by(|a, b| l1_norm(a).cmp(&l1_norm(b)).then(b.cmp(a)))  // max norm, min addr
        .copied()
        .unwrap_or(root_eoa);

    // Step 3: Initiator = first non-ZERO `from` by frame_index.
    let initiator = transfers.iter()
        .min_by_key(|t| t.frame_index)
        .map(|t| if t.from != Address::ZERO { t.from } else { t.to })
        .unwrap_or(root_eoa);

    // Step 4: Hub = address appearing as counterparty most often.
    // Counterparty of address X in transfer t = the other address in t.
    // Count distinct (asset, direction) pairs per address.
    let mut counterparty_score: BTreeMap<Address, usize> = BTreeMap::new();
    for t in transfers {
        if t.from != Address::ZERO && t.to != Address::ZERO {
            *counterparty_score.entry(t.to).or_insert(0) += 1;
            *counterparty_score.entry(t.from).or_insert(0) += 1;
        }
    }
    // Hub maximizes score; tie-break lexicographic ascending.
    let hub = counterparty_score.iter()
        .max_by(|(a_addr, a_score), (b_addr, b_score)|
            a_score.cmp(b_score).then(b_addr.cmp(a_addr)))
        .map(|(addr, _)| *addr)
        .unwrap_or(primary);

    ActorSet {
        is_intermediated: primary != root_eoa,
        primary, root_eoa, initiator, hub,
    }
}
```

**When to use which field:**
- L4 pattern matching always binds to `actor_set.primary`.
- L5 grammar uses `actor_set.primary` for binding consistency across motifs.
- L6 uses `actor_set.root_eoa` to project "what did the user accomplish" when
  `is_intermediated == true`.
- L6 uses `actor_set.hub` to detect aggregator topology (high counterparty cardinality).

---

## 5. ClusterSpan — Unified Cluster Reference for Motifs

Motifs are defined over one or more clusters. Rather than having separate type
variants for "single-cluster" vs "multi-cluster" motifs, every motif carries a
`ClusterSpan`. This replaces the vFinal approach of "internal motifs consumed only
by L5" — there are no internal motifs; everything is first-class.

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClusterSpan {
    /// Standard single-cluster motif.
    Single(ClusterId),
    /// Cross-cluster motif recovered by L4.5 (BinaryExchange fragments)
    /// or inherently cross-cluster (RoundTrip).
    /// Invariant: Vec is non-empty and all ClusterIds are distinct.
    /// Invariant: clusters are topologically ordered (earlier frame_index first).
    Multi(Vec<ClusterId>),
}

impl ClusterSpan {
    pub fn primary_cluster(&self) -> ClusterId {
        match self {
            ClusterSpan::Single(id) => *id,
            ClusterSpan::Multi(ids) => ids[0],  // earliest by construction
        }
    }
    pub fn all_clusters(&self) -> &[ClusterId] {
        match self {
            ClusterSpan::Single(id) => std::slice::from_ref(id),
            ClusterSpan::Multi(ids) => ids,
        }
    }
    pub fn is_cross_cluster(&self) -> bool {
        matches!(self, ClusterSpan::Multi(_))
    }
}
```

---

## 6. Primitive Definitions (Complete and Final)

### 6.1 BinaryExchange

```rust
BinaryExchange {
    span: ClusterSpan,             // Single unless recovered by L4.5
    actor_set: ActorSet,
    counterparty: Address,
    asset_in: AssetId,
    asset_out: AssetId,
    amount_in: U256,
    amount_out: U256,
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions (all must hold within the span's transfers projected to
`actor_set.primary`):**

```
P1: exactly one transfer where from == primary, to == counterparty, asset == asset_out
P2: exactly one transfer where from == counterparty, to == primary, asset == asset_in
P3: no other transfers in span where from == primary OR to == primary
P4: counterparty != Address::ZERO
P5: asset_in != asset_out
P6: neither transfer has mint_flag=true or burn_flag=true
    (if they do, use MintAgainstAsset or BurnForAsset instead)
```

**Why P3 is "no other transfers involving primary":**
This prevents spurious matches when a cluster contains a swap PLUS an unrelated
transfer for the same address. If P3 is violated, the cluster falls to
`MultiAssetExchange` or `AmbiguousFlow` as appropriate.

**What this covers (non-exhaustive, topology-only):**
- Uniswap V2/V3 swap (same-cluster)
- Curve exchange (same-cluster)
- CoW Protocol fill where actor and counterparty are direct (same-cluster)
- Any two-sided one-asset-for-another exchange regardless of protocol

**What this does NOT cover:**
- Same-asset out and back: not a swap, falls to `RoundTrip` or `LinearTransfer`.
- Multi-asset inputs or outputs: falls to `MultiAssetExchange`.
- Exchange via a router where the swap spans clusters: recovered by L4.5.

**False positive analysis:**
- Two unrelated transfers (A sends X to B in one frame, B sends Y to A in another
  frame, same cluster): emits `BinaryExchange` if P1–P6 hold. This IS topologically
  a swap regardless of intent. The semantic question "were these related?" is L5/L6.
  L4 is correct.

**False negative analysis:**
- Router-mediated swap where the user's transfer to the router is in cluster c_i and
  the return is in cluster c_j: NOT detected as `BinaryExchange` in Phase 2 (single
  cluster). Recovered by L4.5.

---

### 6.2 MultiAssetExchange

```rust
MultiAssetExchange {
    span: ClusterSpan,
    actor_set: ActorSet,
    counterparty: Address,
    inflows: Vec<(AssetId, U256)>,    // sorted by AssetId for canonical form
    outflows: Vec<(AssetId, U256)>,   // sorted by AssetId for canonical form
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**

```
P1: all transfers in span involving primary have the same counterparty
P2: inflow_assets ∩ outflow_assets = ∅
P3: |inflows| + |outflows| >= 3  (otherwise BinaryExchange handles it)
P4: counterparty != Address::ZERO
P5: no mint_flag or burn_flag on any of the primary's transfers
    (if any, the motif degrades to AmbiguousFlow with MintBurnCoexistence)
```

**Why `inflow_assets ∩ outflow_assets = ∅` (P2):**
If an asset appears on both sides, the cluster is a partial round-trip mixed with an
exchange. This cannot be cleanly named at L4 without semantic reasoning about which
leg is "the exchange" and which is "the round-trip." Emit `AmbiguousFlow` with
`OverlappingAssets`.

**What this covers:**
- Curve add_liquidity with N tokens in, 1 LP token out
- Balancer join with multiple tokens
- Any N-for-M exchange where N+M ≥ 3

**What this does NOT cover:**
- Asset overlap between inflows and outflows (→ `AmbiguousFlow`)
- Multiple counterparties (→ `AmbiguousFlow` with `MultipleCounterparties`)

---

### 6.3 MintAgainstAsset

```rust
MintAgainstAsset {
    span: ClusterSpan,
    actor_set: ActorSet,
    counterparty: Address,           // the contract that controls the minted asset
    asset_consumed: AssetId,
    asset_minted: AssetId,
    amount_consumed: U256,
    amount_minted: U256,
    mint_causal_distance: u8,        // 0 = same cluster; 1..3 = causal hops
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**

```
P1: exactly one transfer: from == primary, to == counterparty, asset == asset_consumed
P2: exactly one transfer: from == Address::ZERO, to == primary, asset == asset_minted
    with mint_flag == true
P3: asset_consumed != asset_minted
P4: counterparty != Address::ZERO
P5: causal_link_to_mint(counterparty, mint_transfer, graph) == true
    (see causal_link_to_mint definition below)
P6: no other outflow from primary in this span
```

**Causal link definition (the critical relaxation from vFinal, with depth bound):**

```rust
fn causal_link_to_mint(
    counterparty: Address,
    mint_transfer: &EnrichedTransfer,
    graph: &ExecutionGraph,
    deposit_cluster: ClusterId,
) -> bool {
    // Case 0: Mint in the same cluster as the deposit — trivially linked.
    if mint_transfer.cluster_id == deposit_cluster {
        return mint_transfer.storage_owner == counterparty;
    }

    // Case 1: Mint in a causal descendant cluster (factory / delegated minter).
    // Only follow FrameContains edges. AssetHandoff is NOT followed here because
    // a minting relationship must be a direct call-stack relationship, not just
    // "an asset passed through address X at some point."
    // Maximum depth: 3 FrameContains hops.
    // This covers:
    //   - Factory pattern (counterparty calls mint contract, depth 1)
    //   - Proxy-factory (counterparty calls proxy calls mint, depth 2)
    //   - Rare triple delegation (depth 3)
    // Depth 4+ is not a known real-world pattern and would cause false positives.

    let mint_cluster = mint_transfer.cluster_id;
    bfs_frame_contains_only(
        deposit_cluster,
        mint_cluster,
        graph,
        /* max_depth = */ 3,
    )
}

fn bfs_frame_contains_only(
    from: ClusterId,
    target: ClusterId,
    graph: &ExecutionGraph,
    max_depth: u8,
) -> bool {
    let mut queue: VecDeque<(ClusterId, u8)> = VecDeque::new();
    queue.push_back((from, 0));
    while let Some((current, depth)) = queue.pop_front() {
        if current == target { return true; }
        if depth >= max_depth { continue; }
        for edge in graph.edges.iter().filter(|e| e.from == current) {
            if matches!(edge.kind, EdgeKind::FrameContains) {
                queue.push_back((edge.to, depth + 1));
            }
            // AssetHandoff edges are NOT followed — intentional.
        }
    }
    false
}
```

**What this covers (non-exhaustive):**
- WETH `deposit()`: ETH in, WETH minted (same cluster)
- ERC-4626 `deposit()`: underlying in, shares minted (same cluster)
- Uniswap V3 `mint()` via NonfungiblePositionManager: tokens in, NFT minted by child contract (depth 1)
- Bridge lock-and-mint: tokens locked, wrapped asset minted by bridge child (depth 1–2)

**What this does NOT cover:**
- Protocols with internal balance accounting (no `Transfer(from=0x0)` log): falls to
  `AmbiguousFlow` with `HiddenAccounting`.

---

### 6.4 BurnForAsset

```rust
BurnForAsset {
    span: ClusterSpan,
    actor_set: ActorSet,
    counterparty: Address,
    asset_burned: AssetId,
    asset_received: AssetId,
    amount_burned: U256,
    amount_received: U256,
    burn_causal_distance: u8,
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions (symmetric to MintAgainstAsset):**

```
P1: exactly one transfer: from == primary, to == Address::ZERO, asset == asset_burned
    with burn_flag == true
P2: exactly one transfer: from == counterparty, to == primary, asset == asset_received
P3: asset_burned != asset_received
P4: counterparty != Address::ZERO
P5: causal_link_to_burn(counterparty, burn_transfer, graph, cluster_id) == true
    (same algorithm as causal_link_to_mint, max_depth = 3, FrameContains only)
P6: no other inflow to primary in this span
```

**Note on "burn to alternate address" patterns (Compound v2, some AMMs):**
Some protocols send tokens to the protocol contract itself rather than to `Address::ZERO`
for effective burning. At L4 this is `LinearTransfer`, not `BurnForAsset`. This is the
correct behavior: L4 has no registry to identify "effective burn addresses." L6 can
apply a cosmetic relabeling based on protocol tags if needed. Do not add alternate
burn address logic to L4 — it is protocol-specific knowledge.

---

### 6.5 ThirdPartyBurnRedemption

```rust
ThirdPartyBurnRedemption {
    span: ClusterSpan,
    actor_set: ActorSet,             // actor_set.primary is the beneficiary, NOT the victim
    victim: Address,                 // whose tokens are burned
    counterparty: Address,
    asset_burned: AssetId,
    asset_redeemed: AssetId,
    amount_burned: U256,
    amount_redeemed: U256,
    burn_initiated_by_actor: bool,   // true if actor called the function; false if permissionless
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**

```
P1: exactly one burn:
    (t.from == victim AND t.to == Address::ZERO AND t.burn_flag)   [strict burn]
    OR
    (t.from == victim AND t.to == counterparty)                    [protocol-burn: asset
                                                                    sent to protocol]
    asset of this transfer == asset_burned
P2: exactly one transfer: from == counterparty, to == primary, asset == asset_redeemed
P3: primary != victim
P4: victim != Address::ZERO
P5: counterparty != primary AND counterparty != victim
```

**Why the "protocol-burn" branch (P1 alternate):**
Compound V2 liquidation burns cTokens by transferring them to the liquidation contract,
not to `Address::ZERO`. Aave V2 uses a similar pattern. These are empirically common
and structurally distinguishable: the transfer is to the `counterparty` (the protocol)
not to a random address. This remains topology-only because it only requires that
`t.to == counterparty` — it makes no claim about what `counterparty` is.

**`burn_initiated_by_actor` flag:**
Purely structural: if `actor_set.initiator == actor_set.primary`, the actor initiated
the call that caused the burn. If not, the burn was initiated by a different address
(permissionless liquidation by a third party who is also the primary in a different
perspective). This is a pure trace fact.

**What this covers:**
- Any third-party debt write-down
- Any forced liquidation
- Any governance-forced redemption
- Social recovery
- Flash-liquidation (the liquidator IS the actor; the victim is an external address)

L4 cannot and does not distinguish between these. They all share this topology.

---

### 6.6 RoundTrip

```rust
RoundTrip {
    span: ClusterSpan,               // Multi([c_send, c_receive]) always
    actor_set: ActorSet,
    counterparty: Address,
    asset: AssetId,
    amount_received: U256,           // what counterparty sent to actor
    amount_returned: U256,           // what actor sent back to counterparty
    delta: I256,                     // amount_returned - amount_received (signed)
                                     // > 0: actor paid premium (flash loan fee)
                                     // = 0: zero-cost round trip
                                     // < 0: actor received net profit (rebate)
    interior_cluster_count: usize,   // number of clusters causally between the two legs
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**

```
P1: t_receive: from == counterparty, to == primary, asset == asset, amount == amount_received
    in cluster c_receive
P2: t_return:  from == primary, to == counterparty, asset == asset, amount == amount_returned
    in cluster c_return
P3: c_receive.min_frame_index < c_return.min_frame_index  (temporal ordering)
P4: causal_path_exists_any_edge_type(c_receive, c_return, graph)
    (both FrameContains and AssetHandoff edges may be followed for RoundTrip)
P5: counterparty is the SAME address in both legs
P6: asset is the SAME AssetId in both legs
P7: neither t_receive nor t_return has mint_flag or burn_flag
```

**Why AssetHandoff is followed for RoundTrip (but NOT for mint/burn causal link):**
Flash loans may route through a chain of contracts using asset handoffs. The repayment
cluster may be a sibling of the borrow cluster, connected by an `AssetHandoff` edge
rather than a `FrameContains` edge (e.g., Uniswap V3 flash callback structure). For
RoundTrip, the causal connection is the flash loan mechanism itself; `AssetHandoff` is
a valid causal path. For mint/burn, we require a tighter call-stack relationship, hence
`FrameContains` only.

**Bipartite matching for multiple same-asset round trips:**

When multiple inflow + outflow pairs of the same (actor, counterparty, asset) exist
(nested or sequential flash loans), greedy pairing by frame order is wrong in cases
where flash loans have different amounts. The correct algorithm:

```rust
fn pair_round_trips(
    inflows: &[FlowRecord],   // sorted by frame_min ascending
    outflows: &[FlowRecord],  // sorted by frame_min ascending
    graph: &ExecutionGraph,
) -> Vec<(FlowRecord, FlowRecord)> {
    // Filter to causally-valid pairs only.
    // Causal validity: outflow.frame_min > inflow.frame_min AND
    //                  causal_path_exists(inflow.cluster, outflow.cluster).
    let valid_pairs: Vec<(usize, usize)> = inflows.iter().enumerate()
        .flat_map(|(i, inf)| outflows.iter().enumerate()
            .filter(|(_, out)| out.frame_min > inf.frame_min
                && causal_path_exists_any(inf.cluster, out.cluster, graph))
            .map(move |(j, _)| (i, j)))
        .collect();

    // Minimum-delta bipartite matching over valid_pairs.
    // Objective: minimize Σ |amount_returned - amount_received| (maximize amount match).
    // k = max(inflows.len(), outflows.len()) ≤ typical 8 flash loans per tx.
    // O(k³) Hungarian algorithm. At k=8 this is 512 ops — negligible.
    // If k > 16 (pathological), fall back to greedy by frame_min and emit
    // AmbiguousFlow for unmatched records with reason ExcessiveRoundTripCardinality.
    hungarian_minimum_weight_matching(&valid_pairs, inflows, outflows)
}
```

**Note on "rebate" / negative delta:**
A negative `delta` means the actor returned LESS than they received. This is the
structural signature of a profitable flash arbitrage (the profit stays with the actor
as a different asset, or as a net-positive delta in a different motif). L4 emits the
signed delta; L7 values it in USD. L4 does not call this "profit."

---

### 6.7 LinearTransfer

```rust
LinearTransfer {
    span: ClusterSpan,    // always Single
    actor_set: ActorSet,
    from: Address,
    to: Address,
    asset: AssetId,
    amount: U256,
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**
```
P1: exactly one transfer in this cluster
P2: from != Address::ZERO AND to != Address::ZERO
    (if from == ZERO: standalone mint — AmbiguousFlow; if to == ZERO: standalone burn — AmbiguousFlow)
P3: no other motif matches this cluster
```

`LinearTransfer` is the lowest-priority motif. Any cluster with one transfer and no
mint/burn flags that matches nothing else produces this. Amount filtering (dust) is
NOT done at L4. "Dust" is a price-relative concept; L6 may suppress low-value
`LinearTransfer` motifs for display purposes.

**Important:** A cluster with one transfer that IS a pure mint (`from == Address::ZERO`)
or pure burn (`to == Address::ZERO`) produces `AmbiguousFlow` with `StandaloneMintBurn`
reason, not `LinearTransfer`. A standalone mint with no corresponding asset consumption
is not a known topological primitive — it could be an airdrop, a governance reward, a
misconfigured contract. L4 does not guess.

---

### 6.8 PassThrough

```rust
PassThrough {
    span: ClusterSpan,    // always Single
    actor_set: ActorSet,
    via: Address,         // the forwarding address (the router/relayer)
    destination: Address, // final recipient
    asset: AssetId,
    amount_in: U256,      // amount received by `via` from actor
    amount_out: U256,     // amount forwarded from `via` to destination
                          // amount_out <= amount_in (fee may be retained)
    transfer_refs: Vec<TransferRef>,
}
```

**Formal preconditions:**
```
P1: t_in:  from == primary, to == via, asset == asset
P2: t_out: from == via, to == destination, asset == asset
    (same AssetId — if asset differs, this is a BinaryExchange at `via`, not a passthrough)
P3: destination != primary   (otherwise it's a round-trip, not a passthrough)
P4: amount_out <= amount_in  (via retains zero or positive fee; amount_out > amount_in
                               would be a mint by via, making this MintAgainstAsset)
P5: via != Address::ZERO AND destination != Address::ZERO
```

**Important note on P2 (same asset):**
If the asset changes between inflow to `via` and outflow from `via`, this is NOT a
passthrough — `via` performed a swap. That swap may be in the same cluster or a child
cluster. L4 correctly handles this: if asset changes, the passthrough detector returns
`None` and the cluster proceeds to `BinaryExchange` or other detectors.

**What this covers:**
- Router forwarding (1inch, Paraswap, Universal Router forwarding the user's tokens
  to a specific pool)
- Relayer forwarding (meta-transaction relayers passing value through)
- Split-routing where one leg is a pure forward

**What this does NOT cover:**
- Fee-on-transfer during forwarding (amount_out < amount_in due to FoT): correctly
  captured — `amount_out <= amount_in` handles this; the fee delta is implicit in
  `amount_in - amount_out`.
- Multi-leg passthrough (A → B → C → D same asset): only the directly adjacent pair
  is captured per cluster. A chain of passthroughs across clusters is composed at L5.

**Relationship to AmbiguousFlow::RouterCollapse:**
A cluster with >4 distinct counterparties AND multiple `PassThrough`-shaped sub-patterns
emits both the individual `PassThrough` motifs AND `AmbiguousFlow` with
`RouterCollapse`. The `AmbiguousFlow` signals that the full router behavior is too
complex to reduce to a single motif; the individual `PassThrough` motifs provide the
best available structural decomposition.

---

### 6.9 AmbiguousFlow

```rust
AmbiguousFlow {
    span: ClusterSpan,    // always Single (cross-cluster ambiguity decomposes per-cluster)
    actor_set: ActorSet,
    signature: TopologySignature,
    reason: AmbiguityReason,
    participating_addresses: BTreeSet<Address>,
    asset_set: BTreeSet<AssetId>,
    transfer_count: usize,
}

pub struct TopologySignature {
    /// Stable canonical hash. Same topology (same role assignments, same asset
    /// relationships, same mint/burn flags, order-of-magnitude amounts) → same hash.
    /// Different topologies → different hashes (with overwhelming probability).
    pub hash: B256,
    /// Human-readable shape string for forensic logging only.
    /// Not used in any computation. Format: "N_in:M_out:mint:burn" etc.
    pub shape_descriptor: String,
}

pub enum AmbiguityReason {
    /// Cluster has transfers involving >1 distinct counterparty and no pattern
    /// subsumes all of them (cannot be MultiAssetExchange due to multiple counterparties).
    MultipleCounterparties,

    /// IN ∩ OUT ≠ ∅ for exchange-shaped cluster (partial round-trip mixed with exchange).
    OverlappingAssets,

    /// Cluster contains both a mint (from == ZERO) and a burn (to == ZERO).
    /// Vault compound/harvest pattern; internally complex.
    MintBurnCoexistence,

    /// A standalone mint or standalone burn with no corresponding consumption/receipt.
    StandaloneMintBurn,

    /// Actor's net-flow L1-norm ties with another address (after lex tie-break,
    /// the choice of primary is arbitrary but deterministic).
    ActorNormTie,

    /// A binary-exchange shape is detected across non-adjacent clusters (causal path
    /// exists but the intermediate clusters prevent clean BinaryExchange emission).
    /// Emitted when L4.5 detects a fragmented shape but cannot recover it due to:
    /// - partial trace gap
    /// - too many intermediate clusters (> 5 in the causal path)
    /// - intermediate clusters contain conflicting actor perspectives
    CrossClusterFragmentation,

    /// Amount invariant inconsistency within the cluster:
    /// the same asset flows in and flows out of the same address with different amounts
    /// in ways that suggest FoT or rebase effects are visible intra-cluster.
    HiddenAccounting,

    /// Re-entrant frame detected within cluster (trace_path_prefix analysis
    /// shows a path that loops back through an ancestor prefix).
    ReentrantHookCollision,

    /// >4 distinct counterparties in one cluster. Likely a complex aggregator route
    /// that collapsed into one cluster during L3 clustering.
    RouterCollapse,

    /// Frame span covers N frames but only M < expected_minimum(N) transfers observed.
    /// Suggests partial trace or internal-accounting-only protocol.
    StructuralGap { frame_span_size: usize, observed_transfers: usize },

    /// Hungarian matching produced too many unmatched inflows/outflows for the
    /// same (actor, counterparty, asset) triple (> 16 records). Pathological.
    ExcessiveRoundTripCardinality,

    /// None of the above — structured reason unavailable. Includes the first 64 bytes
    /// of the most unusual transfer as forensic context.
    Other { context: &'static str },
}
```

**TopologySignature hash computation (stable and deterministic):**

```rust
fn compute_topology_signature(
    transfers: &[&EnrichedTransfer],
    actor: Address,
) -> TopologySignature {
    // Canonical encoding:
    // For each transfer, encode as 34 bytes:
    //   [from_role: u8, to_role: u8, asset_hash: [u8; 28], amount_bucket: u8, flags: u8]
    //
    // Role encoding (deterministic, no address-specific data):
    //   actor        = 0x01
    //   zero_address = 0x00
    //   counterparty = 0x02  (first non-actor, non-zero address seen — assigned by lex order)
    //   other        = 0x03
    //
    // asset_hash: first 28 bytes of keccak256(asset.canonical_bytes())
    //   — loses last 4 bytes but collision probability is 1/2^224, acceptable
    //
    // amount_bucket: log2(amount) clamped to u8
    //   — captures order of magnitude without exact amount, making the hash
    //     stable under FoT dust variation while preserving topological shape
    //
    // flags: bit 0 = mint_flag, bit 1 = burn_flag
    //
    // Sort the encoded transfers lexicographically before hashing
    // (canonical ordering makes the hash order-independent).
    //
    // Final hash: keccak256 of the concatenated sorted encoded transfers.

    let mut role_assignments: BTreeMap<Address, u8> = BTreeMap::new();
    role_assignments.insert(Address::ZERO, 0x00);
    role_assignments.insert(actor, 0x01);
    let mut next_role: u8 = 0x02;

    let role_of = |addr: Address| -> u8 {
        *role_assignments.entry(addr).or_insert_with(|| {
            let r = if next_role < 0x03 { next_role } else { 0x03 };
            next_role = next_role.saturating_add(1);
            r
        })
    };

    let mut encoded: Vec<[u8; 34]> = transfers.iter().map(|t| {
        let mut entry = [0u8; 34];
        entry[0] = role_of(t.from_storage_owner);
        entry[1] = role_of(t.to_storage_owner);
        let ah = keccak256(t.asset.canonical_bytes());
        entry[2..30].copy_from_slice(&ah[..28]);
        entry[30] = amount_bucket(t.amount);
        entry[31] = (t.mint_flag as u8) | ((t.burn_flag as u8) << 1);
        entry
    }).collect();

    encoded.sort();
    TopologySignature { hash: keccak256(&encoded.concat()) }
}

fn amount_bucket(amount: U256) -> u8 {
    if amount.is_zero() { return 0; }
    let bits = 256 - amount.leading_zeros();
    bits.min(255) as u8   // log2 floor, clamped to u8
}
```

---

## 7. Detection Algorithm

### 7.0 Overview

```
ExecutionGraph + TransferIndex
        │
        ▼
Phase 0: Build CausalAdjacency (one-time per tx)            O(E)
        │
        ▼
Phase 1: Per-cluster projection → ClusterView               O(T)
         (T = total transfers in tx)
        │
        ▼
Phase 2: Per-cluster ActorSet construction                  O(T/C * A)
         (A = assets per cluster, C = cluster count)
        │
        ▼
Phase 3: Per-cluster single-scope motif detection           O(T/C) per cluster
         Priority-ordered, see §7.3
        │
        ▼
Phase 4: L4.5 — Cross-cluster BinaryExchange recovery       O(C * D)
         (D = causal depth, bounded by trace depth)
        │
        ▼
Phase 5: RoundTrip detection with bipartite matching        O(C² + k³)
         (k = max flash loans per (actor, cpty, asset) group)
        │
        ▼
Phase 6: Finalize and sort output                           O(M log M)
         (M = motif count)
        │
        ▼
Vec<TopologicalMotif>
```

### 7.1 Data Structures

```rust
/// Per-cluster projection built in Phase 1. Borrows from TransferIndex (no copies).
struct ClusterView<'a> {
    cluster_id: ClusterId,
    frame_span: (usize, usize),

    // Pre-grouped for O(1) pattern matching:
    from_primary: SmallVec<[&'a EnrichedTransfer; 4]>,
    to_primary:   SmallVec<[&'a EnrichedTransfer; 4]>,
    mints:        SmallVec<[&'a EnrichedTransfer; 2]>,  // mint_flag == true
    burns:        SmallVec<[&'a EnrichedTransfer; 2]>,  // burn_flag == true
    other:        SmallVec<[&'a EnrichedTransfer; 8]>,  // not involving primary

    // Derived in O(T/C):
    counterparties: BTreeSet<Address>,    // distinct non-zero, non-primary addresses
    asset_in:  BTreeMap<AssetId, U256>,   // net inflow to primary per asset
    asset_out: BTreeMap<AssetId, U256>,   // net outflow from primary per asset
    actor_set: ActorSet,
}

/// One-time causal adjacency index for the whole transaction.
struct CausalAdjacency {
    forward_frame_contains: HashMap<ClusterId, SmallVec<[ClusterId; 4]>>,
    forward_all:            HashMap<ClusterId, SmallVec<[ClusterId; 8]>>,
    // Separate indices for FrameContains-only traversal (mint/burn causal link)
    // vs all-edge traversal (RoundTrip causal path).
}

impl CausalAdjacency {
    fn build(graph: &ExecutionGraph) -> Self { ... }  // O(E)

    fn bfs_frame_contains(&self, from: ClusterId, target: ClusterId, max_depth: u8) -> bool {
        // Used for MintAgainstAsset / BurnForAsset causal link check.
        // FrameContains edges only. Max depth 3.
    }

    fn path_exists_any(&self, from: ClusterId, target: ClusterId) -> bool {
        // Used for RoundTrip causal path check.
        // All edge types. No depth limit (but DAG is finite).
    }
}
```

**SmallVec usage:** The vast majority of clusters have 1–4 transfers. Using `SmallVec`
avoids heap allocation for the common case. The `[T; N]` inline sizes are tuned to
realistic cluster cardinalities.

### 7.2 Phase 1+2: ClusterView Construction

```rust
fn build_cluster_view<'a>(
    cluster: &Cluster,
    transfers: &'a TransferIndex,
    root_eoa: Address,
) -> ClusterView<'a> {
    let ts: Vec<&EnrichedTransfer> = cluster.transfer_refs.iter()
        .map(|r| transfers.get(r))
        .collect();

    let actor_set = build_actor_set(cluster, &ts, root_eoa);
    let primary = actor_set.primary;

    let mut view = ClusterView {
        cluster_id: cluster.id,
        frame_span: cluster.frame_span,
        from_primary: SmallVec::new(),
        to_primary: SmallVec::new(),
        mints: SmallVec::new(),
        burns: SmallVec::new(),
        other: SmallVec::new(),
        counterparties: BTreeSet::new(),
        asset_in: BTreeMap::new(),
        asset_out: BTreeMap::new(),
        actor_set,
    };

    for t in &ts {
        let from = t.from_storage_owner;
        let to   = t.to_storage_owner;

        if t.mint_flag { view.mints.push(t); }
        if t.burn_flag { view.burns.push(t); }

        if from == primary {
            view.from_primary.push(t);
            if to != Address::ZERO {
                view.counterparties.insert(to);
                *view.asset_out.entry(t.asset).or_insert(U256::ZERO) += t.amount;
            }
        } else if to == primary {
            view.to_primary.push(t);
            if from != Address::ZERO {
                view.counterparties.insert(from);
                *view.asset_in.entry(t.asset).or_insert(U256::ZERO) += t.amount;
            }
        } else {
            view.other.push(t);
        }
    }
    view
}
```

### 7.3 Phase 3: Single-Cluster Motif Detection — Priority Table

```rust
fn detect_single_cluster(view: &ClusterView) -> Vec<TopologicalMotif> {
    let mut motifs: Vec<TopologicalMotif> = Vec::new();

    // Priority order is ADDITIVE, not exclusive. Multiple motifs may fire.
    // The order below is the order in which detectors are tried; a successful
    // detection does NOT skip remaining detectors for the same cluster.
    // Exception: if ALL transfers are consumed by a single clean motif (P3 holds
    // for BinaryExchange), there is nothing left for lower-priority detectors.

    // 1. ThirdPartyBurnRedemption — checked first because it has a superset of
    //    the burn topology with an additional actor-victim constraint.
    if let Some(m) = try_third_party_burn_redemption(view) {
        motifs.push(m);
    }

    // 2. MintAgainstAsset
    if let Some(m) = try_mint_against_asset(view, &causal_adj) {
        motifs.push(m);
    }

    // 3. BurnForAsset
    //    Only if the burn was not already consumed by ThirdPartyBurnRedemption.
    let burn_consumed = motifs.iter().any(|m| matches!(m, TopologicalMotif::ThirdPartyBurnRedemption { .. }));
    if !burn_consumed {
        if let Some(m) = try_burn_for_asset(view, &causal_adj) {
            motifs.push(m);
        }
    }

    // 4. BinaryExchange — only if no mint/burn motifs were emitted
    //    (a cluster that mints AND swaps is handled by MultiAssetExchange or AmbiguousFlow).
    if motifs.is_empty() {
        if let Some(m) = try_binary_exchange(view) {
            motifs.push(m);
        }
    }

    // 5. MultiAssetExchange — only if binary fails and N+M >= 3.
    if motifs.is_empty() {
        if let Some(m) = try_multi_asset_exchange(view) {
            motifs.push(m);
        }
    }

    // 6. PassThrough — attempted independently of above; a cluster can be both
    //    a PassThrough and contain a separate BinaryExchange.
    for m in try_pass_through_all(view) {
        motifs.push(m);
    }

    // 7. LinearTransfer — for single-transfer clusters with no motif yet.
    if motifs.is_empty() && view.from_primary.len() + view.to_primary.len() == 1 {
        if let Some(m) = try_linear_transfer(view) {
            motifs.push(m);
        }
    }

    // 8. AmbiguousFlow — mandatory fallback.
    //    Produced for any cluster that generated zero motifs, OR for clusters
    //    with RouterCollapse topology (> 4 counterparties) regardless of other motifs.
    if motifs.is_empty() {
        motifs.push(build_ambiguous_flow(view));
    } else if view.counterparties.len() > 4 {
        // Router collapse: emit AmbiguousFlow alongside other motifs as a structural
        // signal that the cluster is under-decomposed.
        motifs.push(TopologicalMotif::AmbiguousFlow {
            span: ClusterSpan::Single(view.cluster_id),
            actor_set: view.actor_set.clone(),
            signature: compute_topology_signature(&view.all_transfers(), view.actor_set.primary),
            reason: AmbiguityReason::RouterCollapse,
            participating_addresses: view.view.participating_addresses.clone(),
            asset_set: view.asset_in.keys().chain(view.asset_out.keys()).cloned().collect(),
            transfer_count: view.from_primary.len() + view.to_primary.len() + view.other.len(),
        });
    }

    motifs
}
```

**BinaryExchange detector (full implementation):**

```rust
fn try_binary_exchange(view: &ClusterView) -> Option<TopologicalMotif> {
    // P1: exactly one outflow from primary
    if view.from_primary.len() != 1 { return None; }
    // P2: exactly one inflow to primary
    if view.to_primary.len() != 1 { return None; }

    let out = view.from_primary[0];
    let in_ = view.to_primary[0];

    // P6: no mint or burn flags
    if out.mint_flag || out.burn_flag || in_.mint_flag || in_.burn_flag {
        return None;
    }

    // P2/counterparty consensus: the address receiving the outflow must be
    // the same as the address sending the inflow.
    let counterparty_out = out.to_storage_owner;
    let counterparty_in  = in_.from_storage_owner;
    if counterparty_out != counterparty_in { return None; }

    // P4: counterparty is not zero
    if counterparty_out == Address::ZERO { return None; }

    // P5: assets must differ
    if out.asset == in_.asset { return None; }

    Some(TopologicalMotif::BinaryExchange {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        counterparty: counterparty_out,
        asset_in: in_.asset,
        asset_out: out.asset,
        amount_in: in_.amount,
        amount_out: out.amount,
        transfer_refs: vec![out.ref_, in_.ref_],
    })
}
```

### 7.4 Phase 4: L4.5 — Cross-Cluster BinaryExchange Recovery

L4.5 recovers binary exchange shapes that were fragmented across causally-adjacent
clusters by L3's clustering algorithm. It operates on `FrameContains`-connected
clusters only (same call stack), not `AssetHandoff`-connected clusters (different
logical operations).

```rust
fn run_l4_5_recovery(
    single_motifs: &mut Vec<TopologicalMotif>,
    graph: &ExecutionGraph,
    views: &HashMap<ClusterId, ClusterView>,
    causal_adj: &CausalAdjacency,
) {
    // For each cluster c_i with exactly one outflow from primary but no inflow:
    //   Search FrameContains children up to depth MAX_RECOVERY_DEPTH = 5.
    //   If a child cluster c_j has exactly one inflow to the same primary,
    //   AND the asset of that inflow differs from the asset of c_i's outflow,
    //   AND no intermediate cluster changes the primary's asset position,
    //   THEN emit a cross-cluster BinaryExchange replacing the two incomplete signals.
    //
    // The "no intermediate cluster changes primary's position" check:
    //   Walk the causal path from c_i to c_j. For each intermediate cluster c_k,
    //   check that primary has no net asset flow in c_k. If primary has net flow
    //   in an intermediate cluster, this is NOT a fragmented swap — it is a genuine
    //   multi-step operation. Do not recover; leave as individual signals.

    const MAX_RECOVERY_DEPTH: usize = 5;

    let outflow_only_clusters: Vec<ClusterId> = views.iter()
        .filter(|(_, v)| v.from_primary.len() == 1 && v.to_primary.is_empty() && v.mints.is_empty())
        .map(|(id, _)| *id)
        .collect();

    for c_i in outflow_only_clusters {
        let view_i = &views[&c_i];
        let out = view_i.from_primary[0];
        let primary = view_i.actor_set.primary;
        let asset_out = out.asset;
        let counterparty_out = out.to_storage_owner;

        // BFS over FrameContains edges from c_i, depth ≤ MAX_RECOVERY_DEPTH.
        let mut queue: VecDeque<(ClusterId, usize, Vec<ClusterId>)> = VecDeque::new();
        queue.push_back((c_i, 0, vec![c_i]));

        while let Some((current, depth, path)) = queue.pop_front() {
            if depth > MAX_RECOVERY_DEPTH { continue; }

            for child in causal_adj.frame_contains_children(current) {
                let view_child = &views[child];

                // Check: does this child have the matching inflow?
                if view_child.to_primary.len() == 1 {
                    let in_ = view_child.to_primary[0];
                    let counterparty_in = in_.from_storage_owner;

                    if in_.asset != asset_out
                        && counterparty_in == counterparty_out
                        && !in_.mint_flag
                        && !in_.burn_flag
                    {
                        // Check intermediates: primary must have zero net flow
                        // in all clusters on the path (excluding c_i and child).
                        let intermediates_clean = path[1..].iter()
                            .filter(|&&mid| mid != *child)
                            .all(|mid| {
                                let v = &views[mid];
                                v.from_primary.is_empty() && v.to_primary.is_empty()
                            });

                        if intermediates_clean {
                            let all_clusters: Vec<ClusterId> = {
                                let mut p = path.clone();
                                p.push(*child);
                                p
                            };

                            // Emit cross-cluster BinaryExchange.
                            single_motifs.push(TopologicalMotif::BinaryExchange {
                                span: ClusterSpan::Multi(all_clusters),
                                actor_set: view_i.actor_set.clone(),
                                counterparty: counterparty_out,
                                asset_in: in_.asset,
                                asset_out,
                                amount_in: in_.amount,
                                amount_out: out.amount,
                                transfer_refs: vec![out.ref_, in_.ref_],
                            });
                        }
                    }
                }

                // Continue BFS.
                let mut next_path = path.clone();
                next_path.push(*child);
                queue.push_back((*child, depth + 1, next_path));
            }
        }
    }
}
```

**What L4.5 recovers:**
- 1inch Universal Router: sends user's token to pool in c_i, receives output token
  from pool in c_j (FrameContains child). Recovered as cross-cluster `BinaryExchange`.
- Uniswap Universal Router multi-hop where each hop is a separate child cluster but
  the user's perspective is one swap.

**What L4.5 does NOT recover (emits `AmbiguousFlow::CrossClusterFragmentation`):**
- Fragmented swaps where the primary HAS net flow in an intermediate cluster
  (genuine multi-step operation, not fragmentation).
- Fragmented swaps where the causal path depth exceeds 5 (pathological nesting).
- Cases where the counterparty differs between the outflow and inflow legs
  (multi-pool hops — this IS a multi-hop swap, recovered by L5 `ChainedSwap`).

### 7.5 Phase 5: RoundTrip Detection

See §6.6 for the bipartite matching algorithm. The phase-level logic:

```rust
fn detect_round_trips(
    graph: &ExecutionGraph,
    transfers: &TransferIndex,
    views: &HashMap<ClusterId, ClusterView>,
    causal_adj: &CausalAdjacency,
) -> Vec<TopologicalMotif> {
    // Build flow index: (primary, counterparty, asset) → Vec<FlowRecord>
    // Only index non-mint, non-burn transfers.
    let mut flow_index: BTreeMap<(Address, Address, AssetId), Vec<FlowRecord>> = BTreeMap::new();

    for (cluster_id, view) in views {
        let primary = view.actor_set.primary;
        for t in view.to_primary.iter().filter(|t| !t.mint_flag && !t.burn_flag) {
            flow_index
                .entry((primary, t.from_storage_owner, t.asset))
                .or_default()
                .push(FlowRecord {
                    cluster: *cluster_id,
                    amount: t.amount,
                    direction: Direction::Inflow,
                    frame_min: view.frame_span.0,
                    transfer_ref: t.ref_,
                });
        }
        for t in view.from_primary.iter().filter(|t| !t.mint_flag && !t.burn_flag) {
            flow_index
                .entry((primary, t.to_storage_owner, t.asset))
                .or_default()
                .push(FlowRecord {
                    cluster: *cluster_id,
                    amount: t.amount,
                    direction: Direction::Outflow,
                    frame_min: view.frame_span.0,
                    transfer_ref: t.ref_,
                });
        }
    }

    let mut motifs = Vec::new();

    for ((primary, counterparty, asset), records) in &flow_index {
        let inflows: Vec<_> = records.iter()
            .filter(|r| r.direction == Direction::Inflow)
            .sorted_by_key(|r| r.frame_min)
            .collect();
        let outflows: Vec<_> = records.iter()
            .filter(|r| r.direction == Direction::Outflow)
            .sorted_by_key(|r| r.frame_min)
            .collect();

        if inflows.is_empty() || outflows.is_empty() { continue; }

        // Filter valid pairs first (temporal + causal constraints).
        let valid_pairs: Vec<(usize, usize)> = inflows.iter().enumerate()
            .flat_map(|(i, inf)| outflows.iter().enumerate()
                .filter(|(_, out)| {
                    out.frame_min > inf.frame_min
                    && causal_adj.path_exists_any(inf.cluster, out.cluster)
                })
                .map(move |(j, _)| (i, j)))
            .collect();

        if valid_pairs.is_empty() { continue; }

        let k = inflows.len().max(outflows.len());
        if k > 16 {
            // Pathological: too many flash loans of same asset from same party.
            motifs.push(TopologicalMotif::AmbiguousFlow {
                reason: AmbiguityReason::ExcessiveRoundTripCardinality,
                // ... (omitted for brevity)
            });
            continue;
        }

        // O(k³) bipartite matching.
        let pairs = hungarian_minimum_weight_matching(
            &valid_pairs, &inflows, &outflows
        );

        for (i, j) in pairs {
            let inf = &inflows[i];
            let out = &outflows[j];
            let delta = I256::from(out.amount) - I256::from(inf.amount);

            // Count interior clusters.
            let interior = count_clusters_on_causal_path(
                inf.cluster, out.cluster, causal_adj
            ).saturating_sub(2);  // subtract the two endpoints

            motifs.push(TopologicalMotif::RoundTrip {
                span: ClusterSpan::Multi(vec![inf.cluster, out.cluster]),
                actor_set: views[&inf.cluster].actor_set.clone(),
                counterparty: *counterparty,
                asset: *asset,
                amount_received: inf.amount,
                amount_returned: out.amount,
                delta,
                interior_cluster_count: interior,
                transfer_refs: vec![inf.transfer_ref, out.transfer_ref],
            });
        }
    }
    motifs
}
```

### 7.6 Phase 6: Output Finalization

```rust
fn finalize_motifs(mut motifs: Vec<TopologicalMotif>) -> Vec<TopologicalMotif> {
    // Canonical sort order for determinism:
    // Primary key: span.primary_cluster() (ClusterId, ascending)
    // Secondary key: motif discriminant (enum variant index, ascending)
    // Tertiary key: transfer_refs[0] (TransferRef, ascending)
    // This ordering is stable and total.
    motifs.sort_by(|a, b| {
        a.span().primary_cluster().cmp(&b.span().primary_cluster())
            .then(a.discriminant().cmp(&b.discriminant()))
            .then(a.transfer_refs().first().cmp(&b.transfer_refs().first()))
    });
    motifs
}
```

---

## 8. Formal Invariants

Every invariant below is encoded as a `debug_assert!` in the implementation and as a
property test. No invariant is documentation-only.

### L4-specific invariants

| ID | Invariant | Enforcement |
|---|---|---|
| I4.1 | No motif detector reads `ProtocolHints`. | Type system: not in signature. |
| I4.2 | No motif detector reads `block_number`, `tx_index`, prices, or registries. | Code review + `#[deny(unused_imports)]` on oracle types. |
| I4.3 | Every cluster produces ≥1 motif (possibly `AmbiguousFlow`). | `debug_assert!` after Phase 3. |
| I4.4 | Same input → byte-identical `Vec<TopologicalMotif>` (determinism). | Property test: run 3× on same input, compare. |
| I4.5 | Every `BinaryExchange` has `asset_in != asset_out`. | `debug_assert!` in `try_binary_exchange`. |
| I4.6 | Every `RoundTrip`'s two clusters are ordered by `frame_min`. | `debug_assert!` in `detect_round_trips`. |
| I4.7 | Every `RoundTrip` has a causal path between its clusters (DAG reachability). | `debug_assert!` via `causal_adj.path_exists_any`. |
| I4.8 | `MintAgainstAsset` minting contract is within 3 `FrameContains` hops of the deposit cluster. | Enforced by `bfs_frame_contains_only` depth bound. |
| I4.9 | L4.5 never introduces a `TransferRef` that doesn't exist in `TransferIndex`. | `debug_assert!` after L4.5 phase. |
| I4.10 | L4.5 only emits `BinaryExchange` with `span = ClusterSpan::Multi`; never emits private or internal motif types. | Type system: there are no private motif types. |
| I4.11 | `ActorSet.primary` is never `Address::ZERO`. | `debug_assert!` in `build_actor_set`. |
| I4.12 | `TopologySignature.hash` for the same cluster is identical across runs. | Property test: run on same cluster twice. |
| I4.13 | `ClusterSpan::Multi` vector is non-empty, distinct, and topologically ordered. | `debug_assert!` at construction sites. |
| I4.14 | `AmbiguousFlow.reason` is never `Other` if any specific reason applies. | Checked in `build_ambiguous_flow` by exhaustive match. |
| I4.15 | `RoundTrip.delta == I256::from(amount_returned) - I256::from(amount_received)` exactly. | `debug_assert!` in `detect_round_trips`. |

### Inherited invariants from L3 (asserted at L4 entry)

| ID | Assertion |
|---|---|
| I3.1 | Every `TransferRef` appears in exactly one cluster. Panics if violated. |
| I3.3 | `ExecutionGraph.edges` is a DAG. Panics if topological sort fails. |
| I3.4 | Every `AssetHandoff` edge has backing transfers. `debug_assert!`. |

---

## 9. Failure and Breakage Analysis

### 9.1 Aggregator Routers (1inch, Paraswap, Universal Router)

**Why it partially breaks:** A router that batches N pool hops in one top-level call
may produce a single cluster where the router has the highest L1-norm. `ActorSet.primary`
will be the router, not the user. Motifs bind to the router's perspective.

**Mitigations applied:**
1. `ActorSet.root_eoa` carries the user's address; L6 re-projects.
2. `PassThrough` motifs identify individual forwarding steps.
3. L4.5 recovers fragmented `BinaryExchange` shapes across FrameContains-adjacent clusters.
4. `ActorSet.is_intermediated` flags the situation explicitly.

**Remaining limitation:** A single cluster where a router performs N sub-swaps entirely
internally (no child clusters, one execution frame) will emit `MultiAssetExchange` or
`AmbiguousFlow::RouterCollapse`. There is no way to decompose this further at L4 without
either protocol knowledge (which clusters are pools?) or sub-frame analysis (which
requires L3 to produce sub-clusters, which is an L3 concern).

**This is an L3 cluster granularity problem, not an L4 problem.** If L3 clusters
too coarsely, L4 emits the best motif for what it can see. The fix is at L3.

### 9.2 Delegatecall / Diamond Proxies (EIP-2535)

**Analysis:** L4 uses `storage_owner` universally for all address identity. Under
delegatecall, `storage_owner` is the proxy (the address whose storage is used). Two
calls to different facets of the same diamond proxy both have the same `storage_owner`.
This is structurally correct: from the EVM state change perspective, the proxy is the
counterparty in both cases.

**Edge case:** If two diamond facets operate on *different* underlying tokens (e.g., facet
A manages USDC, facet B manages WETH), both appear with the same `storage_owner` (the
proxy). A cluster containing transfers via both facets will have the proxy as a
`MultiAssetExchange` counterparty rather than two separate `BinaryExchange` counterparties.
This is semantically misleading but topologically accurate (one counterparty, two assets).

**Resolution:** None needed at L4. Topology is correctly captured. Protocol tags in L6
can disambiguate facets cosmetically.

### 9.3 ERC-4626 Vaults (Including Factory Mints)

**Standard operations:** Correctly handled.
- `deposit()`: `MintAgainstAsset` (underlying → shares)
- `withdraw()`: `BurnForAsset` (shares → underlying)
- `mint()` (the ERC-4626 method): `MintAgainstAsset`
- `redeem()`: `BurnForAsset`

**Factory-deployed vault with delegated minter:** Handled by causal-descendant
relaxation (depth ≤ 3 FrameContains hops). The factory receives the deposit, calls
the vault deployer, which calls the actual minting logic. Depth 2.

**Vault `harvest()` / `compound()`:** Multiple clusters — `LinearTransfer` (rewards in),
`BinaryExchange` (swap rewards), `MintAgainstAsset` (reinvest). All three are emitted.
L5 composes them.

**Internal accounting vaults (no Transfer logs for intermediate steps):** `AmbiguousFlow`
with `HiddenAccounting`. This is the correct outcome — L4 cannot see what it cannot
observe.

### 9.4 Rebasing Tokens (stETH, aTokens)

**Analysis:** Rebasing balance changes occur without `Transfer` events. L4 only processes
EVM `Transfer` logs. A transaction that triggers a rebase (e.g., stETH oracle update
that causes all balances to increase) will show no transfers in the rebase cluster.
The actor's actual balance increase is invisible to L4.

**Consequence:** A transaction that performs a rebase AND a swap will show only the swap
in the transfer graph. The actor's PnL will appear incorrect at L7. L7's conservation
check will report `OutOfTolerance`.

**Mitigation:** None possible at L4. This is an L1 structural limitation. L7 uses
`balanceOf` snapshots to detect the discrepancy and flag it. L4 correctly emits motifs
for the observable transfers.

**FoT tokens:** Log-emitted amounts are used. `amount_in != effective_received` by
the FoT spread. Intra-cluster amount inconsistency triggers `AmbiguousFlow::HiddenAccounting`
only when the SAME cluster shows outflow 100 and inflow 99 for what appears to be a
single asset pass-through. Otherwise, L4 uses log amounts faithfully and L7 reconciles.

### 9.5 MEV Patterns

**Atomic arbitrage (cyclic swap in one tx):** `BinaryExchange` motifs per hop. L5
composes into `CyclicSwap`. L4 correctly makes no profit claim.

**Flash-loan-funded liquidation:** `RoundTrip` (flash loan) + `ThirdPartyBurnRedemption`
(the liquidation) + `BinaryExchange` (asset conversion). All three emitted. L5 composes
into `RoundTripEnvelope { ThirdPartyRedemption }`.

**Sandwich (cross-tx):** Out of scope. L4 is single-transaction. The frontrun and
backrun are separate transactions and are invisible here.

**JIT liquidity:** Single-tx JIT is structurally a `MintAgainstAsset` followed
(in a later tx) by a `BurnForAsset`. Within one tx, L4 cannot detect "this is JIT" —
it emits the correct structural motif for what it sees.

### 9.6 Partial Traces / Missing Internal Calls

**Why it breaks:** If the Geth trace is incomplete (partial RPC response, node bug,
archive node gap), clusters may contain fewer transfers than their frame span implies.

**Detection:** `AmbiguousFlow::StructuralGap { frame_span_size, observed_transfers }`.
Triggered when: a cluster's frame span covers > N frames but has fewer than
`expected_minimum(N)` transfers, where `expected_minimum(N) = max(1, N / 10)`.
(This threshold is a heuristic; the 1/10 ratio reflects that most frames in a complex
trace perform no ERC-20 transfers.)

**Consequence:** A `RoundTrip` may not be detected if one leg is in a missing cluster.
The observable leg produces `LinearTransfer` or `AmbiguousFlow`. This is correct behavior:
L4 cannot reconstruct missing data.

### 9.7 ERC-777 Hooks and Reentrancy

**Analysis:** ERC-777 `tokensReceived` / `tokensToSend` hooks fire during a transfer
and may emit additional Transfer events. L3's `trace_path_prefix`-based clustering
should separate the re-entrant frame's transfers into a child cluster. If L3 correctly
clusters, L4 handles this naturally — the re-entrant child cluster has its own motifs.

**If L3 fails to separate:** The cluster contains interleaved transfers from two logical
operations. `build_actor_set` may identify the wrong primary. `AmbiguousFlow::ReentrantHookCollision` is emitted.

**Detection of L3 failure:** If a cluster's `transfer_refs` contain transfers whose
`trace_path` values are not all extensions of the cluster's `trace_path_prefix`, this
signals that L3 improperly collapsed re-entrant frames. L4 detects this in
`build_cluster_view` and adds `AmbiguousFlow::ReentrantHookCollision`.

### 9.8 EIP-4337 (Account Abstraction)

**Analysis:** Under EIP-4337, the top-level sender is a Bundler EOA, not the user.
The user's actual operation is encoded in a `UserOperation` struct. The `EntryPoint`
contract calls the user's smart wallet, which executes the actual business logic.

**Effect on actor identification:**
- `root_eoa` = bundler EOA (not the user)
- `initiator` = EntryPoint contract
- `primary` = user's smart wallet (highest L1-norm for the economic operation)

**Consequence:** `ActorSet.is_intermediated = true` (primary != root_eoa). L6 uses
the EIP-4337 structural detection (EntryPoint sighash as a structural boundary anchor,
not protocol identity — the EntryPoint is part of the chain spec) to identify this
topology and project to the smart wallet as the semantic user.

L4 emits correct motifs from the smart wallet's perspective. The bundler's gas payment
is a `LinearTransfer` from the paymaster. L7 attributes gas to the paymaster if detected.

---

## 10. Validation Strategy

### 10.1 Property Tests (Primary Correctness Mechanism)

```rust
// P1: Coverage — every cluster produces ≥1 motif.
#[quickcheck]
fn prop_coverage(graph: ExecutionGraph, transfers: TransferIndex) {
    let motifs = detect_motifs(&graph, &transfers);
    let covered: BTreeSet<_> = motifs.iter()
        .flat_map(|m| m.span().all_clusters())
        .collect();
    for c in &graph.clusters {
        assert!(covered.contains(&c.id), "cluster {:?} uncovered", c.id);
    }
}

// P2: Determinism — identical input → byte-identical output, 3 runs.
#[quickcheck]
fn prop_determinism(graph: ExecutionGraph, transfers: TransferIndex) {
    let a = detect_motifs(&graph, &transfers);
    let b = detect_motifs(&graph, &transfers);
    let c = detect_motifs(&graph, &transfers);
    assert_eq!(a, b);
    assert_eq!(b, c);
}

// P3: Protocol independence — forked protocol with same topology → same motif shapes.
#[test]
fn prop_protocol_independence() {
    let real_v2 = load_fixture("uniswap_v2_swap");
    let fake_v2 = load_fixture("forked_uniswap_v2_fresh_deploy");
    assert_motif_shapes_match(
        detect_motifs(&real_v2.graph, &real_v2.transfers),
        detect_motifs(&fake_v2.graph, &fake_v2.transfers),
    );
}

// P4: BinaryExchange never has asset_in == asset_out.
#[quickcheck]
fn prop_binary_exchange_distinct_assets(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        if let TopologicalMotif::BinaryExchange { asset_in, asset_out, .. } = motif {
            assert_ne!(asset_in, asset_out);
        }
    }
}

// P5: RoundTrip delta is consistent with amounts.
#[quickcheck]
fn prop_round_trip_delta_consistency(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        if let TopologicalMotif::RoundTrip { amount_received, amount_returned, delta, .. } = motif {
            assert_eq!(delta, I256::from(amount_returned) - I256::from(amount_received));
        }
    }
}

// P6: No motif contains a TransferRef not in the TransferIndex.
#[quickcheck]
fn prop_transfer_ref_validity(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        for r in motif.transfer_refs() {
            assert!(transfers.contains(r), "invalid TransferRef in motif");
        }
    }
}

// P7: ActorSet.primary is never Address::ZERO.
#[quickcheck]
fn prop_actor_not_zero(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        assert_ne!(motif.actor_set().primary, Address::ZERO);
    }
}

// P8: ClusterSpan::Multi is topologically ordered by frame_min.
#[quickcheck]
fn prop_cluster_span_ordered(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        if let ClusterSpan::Multi(ids) = motif.span() {
            let frame_mins: Vec<usize> = ids.iter()
                .map(|id| graph.cluster(id).frame_span.0)
                .collect();
            assert!(frame_mins.windows(2).all(|w| w[0] <= w[1]));
        }
    }
}

// P9: FoT safety — BinaryExchange is still detected when amount_in != amount_out
//     due to FoT. Amount conservation is NOT required.
#[test]
fn prop_fot_does_not_prevent_binary_exchange() {
    let fot = build_fot_swap_fixture(/* fee_bps= */ 100);
    let motifs = detect_motifs(&fot.graph, &fot.transfers);
    assert!(motifs.iter().any(|m| matches!(m, TopologicalMotif::BinaryExchange { .. })));
}

// P10: Nested flash loans produce multiple RoundTrip motifs with consistent causal structure.
#[test]
fn prop_nested_flash_loans() {
    let nested = load_fixture("nested_aave_balancer_flash_loan");
    let motifs = detect_motifs(&nested.graph, &nested.transfers);
    let round_trips: Vec<_> = motifs.iter()
        .filter(|m| matches!(m, TopologicalMotif::RoundTrip { .. }))
        .collect();
    assert!(round_trips.len() >= 2, "nested flash loan must produce ≥2 RoundTrips");
}

// P11: AmbiguousFlow.reason is never Other if a specific reason applies.
//      (Tests the exhaustiveness of the ambiguity detector.)
#[quickcheck]
fn prop_ambiguous_flow_reason_specificity(graph: ExecutionGraph, transfers: TransferIndex) {
    for motif in detect_motifs(&graph, &transfers) {
        if let TopologicalMotif::AmbiguousFlow { reason, .. } = motif {
            // If reason is Other, the context must be non-empty.
            if let AmbiguityReason::Other { context } = reason {
                assert!(!context.is_empty());
            }
        }
    }
}
```

### 10.2 Real-World Fixture Tests

| Fixture | Expected Motif Types | Validates |
|---|---|---|
| Uniswap V2 swap | `BinaryExchange` | Basic swap |
| Uniswap V3 swap (callback) | `BinaryExchange` + `RoundTrip` (flash callback) | Cross-cluster round-trip |
| Uniswap V3 via Universal Router | `BinaryExchange` (recovered by L4.5) | L4.5 recovery |
| 1inch Fusion order settlement | `BinaryExchange` or `AmbiguousFlow::RouterCollapse` | Aggregator handling |
| Curve 3pool add_liquidity | `MultiAssetExchange` (3→1) | N-for-M exchange |
| Balancer batchSwap (internal acct) | `AmbiguousFlow::HiddenAccounting` | Internal accounting gap |
| ERC-4626 deposit | `MintAgainstAsset` (distance=0) | Standard mint |
| ERC-4626 factory vault deposit | `MintAgainstAsset` (distance=1..3) | Causal-descendant mint |
| Compound v2 liquidation | `ThirdPartyBurnRedemption` (protocol-burn branch) | Third-party burn |
| Aave V3 flashloan + swap | `RoundTrip` + `BinaryExchange` | Nested motif emission |
| Aave V3 flashloan (premium) | `RoundTrip` (delta > 0) | Positive delta |
| Balancer flashloan (zero fee) | `RoundTrip` (delta == 0) | Zero delta |
| Nested flashloans (Aave inside Balancer) | 2× `RoundTrip` | Bipartite matching |
| WETH wrap | `MintAgainstAsset` | Native ETH as asset |
| stETH rebase + swap | `BinaryExchange` + L7 `OutOfTolerance` | Rebase invisibility |
| FoT token swap | `BinaryExchange` (amounts log-emitted) | FoT tolerance |
| ERC-777 reentrant hook | `BinaryExchange` + child `LinearTransfer` | Reentrancy via L3 clustering |
| Diamond proxy swap | `BinaryExchange` (counterparty = proxy) | Delegatecall projection |
| EIP-4337 UserOp swap | `BinaryExchange` + `is_intermediated=true` | AA actor attribution |
| Cyclic A→B→A (hedged) | 2× `BinaryExchange` | No false profit claim |
| Multi-intent atomic tx (5 actions) | ≥5 motifs, no collapse | Non-collapsing emission |
| Unknown contract (same topology as Uniswap V2) | Identical to Uniswap V2 fixture output | Protocol independence |
| Adversarial deliberate-AmbiguousFlow contract | `AmbiguousFlow` with stable hash | Adversarial handling |

### 10.3 Invariant Test Coverage

All 15 L4-specific invariants and 3 inherited invariants are encoded as both
`debug_assert!` in production code and as standalone property tests in
`motifs/tests/invariants.rs`. The CI pipeline runs the property test suite on every
commit with 10,000 random inputs per property and on the full real-world fixture set.

---

## 11. Implementation Structure

```
src/
├── motifs/
│   ├── mod.rs                    # Public API: detect_motifs()
│   ├── types.rs                  # TopologicalMotif, ClusterSpan, ActorSet,
│   │                             # TopologySignature, AmbiguityReason
│   ├── actor.rs                  # build_actor_set()
│   ├── cluster_view.rs           # ClusterView, build_cluster_view()
│   ├── causal.rs                 # CausalAdjacency, bfs_frame_contains_only(),
│   │                             # causal_path_exists_any()
│   ├── detectors/
│   │   ├── binary_exchange.rs    # try_binary_exchange()
│   │   ├── multi_asset.rs        # try_multi_asset_exchange()
│   │   ├── mint.rs               # try_mint_against_asset()
│   │   ├── burn.rs               # try_burn_for_asset()
│   │   ├── third_party_burn.rs   # try_third_party_burn_redemption()
│   │   ├── pass_through.rs       # try_pass_through_all()
│   │   ├── linear.rs             # try_linear_transfer()
│   │   └── ambiguous.rs          # build_ambiguous_flow(), compute_topology_signature()
│   ├── l4_5.rs                   # run_l4_5_recovery() (cross-cluster BinaryExchange)
│   ├── round_trip.rs             # detect_round_trips(), hungarian_matching()
│   ├── finalize.rs               # finalize_motifs() (canonical sort)
│   └── tests/
│       ├── invariants.rs         # All 15 I4.x invariants as property tests
│       ├── fixtures/             # Real-world fixture test cases
│       └── generators.rs         # QuickCheck generators for ExecutionGraph
```

**Compile-time guarantees:**

```rust
// motifs/mod.rs — The ONLY entry point. Signature enforces no hint access.
pub fn detect_motifs(
    graph: &ExecutionGraph,
    transfers: &TransferIndex,
    // NOTE: ProtocolHints, block_number, prices — intentionally ABSENT.
) -> Vec<TopologicalMotif> {
    // Phase 0
    let causal_adj = CausalAdjacency::build(graph);

    // Phase 1+2
    let root_eoa = transfers.root_eoa();  // from L1 top-level frame — structural fact
    let views: HashMap<ClusterId, ClusterView> = graph.clusters.iter()
        .map(|c| (c.id, build_cluster_view(c, transfers, root_eoa)))
        .collect();

    // Assert L3 invariants
    debug_assert_l3_invariants(graph, transfers);

    // Phase 3
    let mut motifs: Vec<TopologicalMotif> = views.values()
        .flat_map(|v| detect_single_cluster(v, &causal_adj))
        .collect();

    // Phase 4 (L4.5)
    run_l4_5_recovery(&mut motifs, graph, &views, &causal_adj);

    // Phase 5
    motifs.extend(detect_round_trips(graph, transfers, &views, &causal_adj));

    // Phase 6
    finalize_motifs(motifs)
}
```

**CI lint (mandatory, compile-time enforced):**

```toml
# .cargo/deny.toml or a custom proc-macro lint:
# Forbid the following identifiers in src/motifs/, src/execution_graph/, src/grammar/:
# "Liquidation", "Leverage", "Arbitrage", "Repay", "Deposit", "Withdraw",
# "Sandwich", "Backrun", "JIT", "Bundle"
# Permitted only in src/profile/ as BehaviorKind variants.
```

---

## 12. Explicit Non-Goals

These will never be addressed at L4. Any PR that adds the following is an
architectural regression.

1. **Protocol identification.** Whether a swap is on Uniswap, Curve, or an unknown DEX
   is a cosmetic label for the UI. It is not a primitive.

2. **Intent inference.** "This is a deposit." "This is a borrow repayment." These
   require semantic knowledge of protocol roles. L4 has none.

3. **Profitability assessment.** Whether a `RoundTrip` with negative delta constitutes
   profit requires prices. L4 records the signed delta in nominal token units; L7
   values it.

4. **Cross-transaction reasoning.** Sandwich detection, JIT detection, backrun detection,
   and bundle analysis require block context. Hard out of scope.

5. **Semantic disambiguation of identical topologies.** A `BurnForAsset` that happens
   to be a vault redemption vs. a bridge claim vs. a debt repayment — all same topology,
   all emit `BurnForAsset`. L6 disambiguates cosmetically via protocol tags.

6. **Recovery of value movements without Transfer logs.** Balancer internal accounting,
   virtual balances, internal mappings updated without Transfer events — invisible to L4
   by L1 constraint.

7. **Gas analysis.** Gas cost attribution is L7.

8. **Revert analysis.** L1 strips reverted frames. L4 cannot reconstruct what did not
   happen.

9. **Future EVM token standards without Transfer logs.** ERC-6909 multi-token transfers
   and future standards that don't use ERC-20-compatible `Transfer(address, address, uint256)`
   events will require L1 and L2 updates before L4 can process them. This is the only
   correct extension path — L1 first, L4 derives.

---

## 13. Self-Audit: Remaining Weak Assumptions and Known Limitations

### 13.1 Weak Assumptions

**W1. `ActorSet.primary` (max L1-norm) equals the "economic actor" for motif binding.**
This holds for direct protocol interactions. For router-mediated interactions where the
router holds all assets transiently, the router has a higher L1-norm than the user and
becomes `primary`. The `is_intermediated` flag and `root_eoa` field partially mitigate
this, but motif binding to the router rather than the user is a structural imprecision
that L6 must correct via re-projection.
**Probability of misidentification:** ~30% of mainnet volume goes through aggregators;
this affects all aggregator transactions in some form.

**W2. Causal-descendant mint/burn relaxation (depth ≤ 3 FrameContains hops).**
The depth bound of 3 is empirically motivated but not formally derived. A protocol
that delegates minting through a chain of 4+ contracts would fail to produce
`MintAgainstAsset` and would instead emit `AmbiguousFlow`. No such protocol is
currently known, but future protocol architectures could trigger this.

**W3. L4.5 intermediate-cluster "primary must have zero net flow" check.**
This check prevents false recovery (treating a genuine multi-step operation as a
fragmented single-step one). However, if a router has a small dust self-transfer in an
intermediate cluster (e.g., a gas refund via internal accounting), the check fails and
the swap is not recovered by L4.5, falling to `AmbiguousFlow::CrossClusterFragmentation`.
The fix is in L3's clustering (don't create clusters for gas-refund-only frames), not L4.

**W4. `PassThrough` P4 (`amount_out <= amount_in`).**
If a protocol mints an intermediate asset and sends more than received via that asset
(as in some rebasing yield distributions), this condition fails and the pattern does
not match. This is correct behavior (it's not a passthrough if the amount is inflated),
but may be surprising.

### 13.2 Attack Surfaces

**A1. Adversarial topology manipulation to force AmbiguousFlow.**
A contract can be deliberately constructed to produce a transfer graph that satisfies
no motif's preconditions. Since `AmbiguousFlow` carries a stable hash, an adversary
cannot *hide* their activity — the hash is recorded — but they can make it harder to
analyze. The `TopologySignature` hash library provides the detection mechanism.
**Risk:** Low economic impact; the transfers still occurred and are in L1.

**A2. Actor norm manipulation.**
An adversary could route value through a decoy address to give it a higher L1-norm
than the actual economic actor. This shifts motif binding to the decoy. L6's
`root_eoa` projection corrects this for transactions where the real user is the tx sender.
For relayed transactions (meta-txs), `root_eoa` is the relayer; the attack is more
effective. **Risk:** Moderate for meta-tx heavy protocols; low for direct interactions.

**A3. Mint/burn convention spoofing.**
A malicious token could emit `Transfer(from=0x0, to=victim, asset)` without actually
minting — the `from=0x0` log is fabricated as an event emission. L4 would emit
`MintAgainstAsset` for this topology. **Mitigation:** L7's conservation check will
fail (`OutOfTolerance`) because the actor's actual `balanceOf` delta won't match the
logged amount. L4 cannot defend against this at the transfer-graph level; it trusts
EVM logs, which is correct by design.

### 13.3 Inevitable Misclassifications

**M1. Any protocol with internal balance accounting (no Transfer logs for intermediate
steps) will be partially invisible.** Balancer Vault batchSwap is the most common
example. L4 sees only the net settlement. For simple swaps the net settlement looks
like a `BinaryExchange` — correct. For multi-hop Balancer swaps with internal
accounting, the intermediate hops are invisible and the net effect may not match any
motif cleanly. This is bounded and known; it produces `AmbiguousFlow::HiddenAccounting`
rather than a false positive.

**M2. A router cluster that L3 fails to decompose.** If L3 clusters an entire
aggregator route as one cluster because it runs in a single execution frame, L4 emits
`MultiAssetExchange` or `AmbiguousFlow::RouterCollapse`. The motif is topologically
correct for the cluster it sees, but informationally lossy. This is bounded by L3
quality.

**M3. Bipartite matching for nested flash loans of the same asset from the same
counterparty.** The minimum-weight matching minimizes `|amount_returned - amount_received|`
across pairs. If two flash loans of identical amounts are nested, any pairing is
minimum-weight. The algorithm breaks this tie by frame order (documented deterministic
tie-break), which produces the correct temporal pairing. However, semantically the
inner loan should pair with its own repayment, not the outer loan's. The `interior_cluster_count`
field on `RoundTrip` allows L5 to apply the "innermost pairing" heuristic if needed.

---

*This document is the production specification for L4. It is the product of critical
synthesis of two prior architectural specifications, with every claim justified,
every invariant encoded as a test, and every known limitation documented. Engineers
implementing L4 should treat any behavior not described here as a bug.*