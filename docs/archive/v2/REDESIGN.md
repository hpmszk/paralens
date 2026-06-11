I've now absorbed the architecture doc, the 6 audits, the supplementary traces, and read the concrete implementation in `src/motifs/`. I'm going to give you my own critique grounded in what the code *actually does* today, not what the doc claims it does.

A note before I begin: the six audits converge on roughly the same fix (FlowSlice + root_eoa projection). I agree that is directionally correct, but every one of those audits also understates the problem. The system's mistake is deeper than "clusters are the wrong boundary." It's a category error about what the engine is trying to compute. I'll explain below.

---

# 1. Critical Failures (ranked by damage)

### F1. The engine computes the wrong object.

You think you're computing "topological motifs over an execution graph." What the code actually computes is: *shapes of transfers grouped by contiguity in the call-trace linearization*. Those are not the same object. The EVM call tree is a **sequential nesting of frames**; the economic semantics of a transaction is a **DAG of asset-position transitions across addresses**. The two topologies do not coincide, they never have, and no amount of "clustering strategy" will make them coincide.

Concretely: a Uniswap V3 swap uses a *callback* pattern. The user's token enters the pool during the callback frame, which is a child of the pool's frame, which is a child of the router's frame. From the call tree, the ERC-20 transfer *from the user* occurs *deeper in the stack* than the ERC-20 transfer *to the user*. From the economic perspective, they are two sides of one atomic swap. Your cluster partition groups by `trace_path_prefix` contiguity; it will *always* put these two transfers in different clusters, and it will *always* be wrong about the swap. The L4.5 recovery is a 300-line patch attempting to undo the damage after the fact. It is not a solution; it is scar tissue.

This is not a "tuning" problem. It is the wrong starting point.

### F2. "Actor" is not a function of a cluster; it's a property of a transaction.

`build_actor_set` chooses `primary` per-cluster by max L1-norm (with a recent fix to prefer `root_eoa` if present). The result, which you can see in Cluster 1 of the routed-swap output, is:

```22:29:docs/debug/1_sup.txt
Actors:
  - primary: 0x881d40..8d300c
  - initiator: 0xdf1939..e781b8
  - root_eoa: 0xdf1939..e781b8
  - hub: 0x881d40..8d300c
  - intermediated: true
```

The code has elevated `0x881d40` (the router) to `primary` because it's the only non-ZERO address with any flow in that cluster. Now every downstream detector projects transfers against the router — which means "did the router get tokens?" is the question it answers, instead of "did the user get tokens?" This is economic nonsense. The router is a pass-through; its per-cluster balance delta is, by construction, near zero across the full transaction. Attributing motifs to it is analytic malpractice.

The recent mitigation ("prefer root_eoa if it appears in any cluster transfer") only fixes the ~20% of clusters where the EOA has a direct transfer. In an aggregator tx, the EOA is absent from most clusters by design — it hands funds to the router once and is done. Your tool has nothing to say about what happens after that. That's the entire problem with the economic layer.

Actors are **transaction-scoped**, not cluster-scoped. `tx.from` is the canonical actor. `tx.to` is the operator. The EntryPoint or the signer-of-UserOp (for AA) is the actor. These are knowable *before you run any clustering*. The engine is trying to infer what it should simply be told.

### F3. Counterparty equality is enforced on the wrong object.

`try_binary_exchange` requires `counterparty_out == counterparty_in`. In an aggregator swap, the user's token is sent to the router, the router sends it to Pool A, Pool A sends a different token back to the router, the router sends it to the user. From the user's perspective, the user sends X to "the router" and receives Y from "the router" — *same counterparty*. Perfect. But the engine sees the router as `primary`, not counterparty, and the pool as the counterparty for one leg only. The two legs never have the same counterparty in any cluster, no matter how you partition.

This is what I mean by category error: the engine asks the wrong question of the wrong object. The correct predicate for `BinaryExchange` is:

> Does the actor's balance change by `−X` of asset A and `+Y` of asset B (where A ≠ B), and does every address *other than the actor and exactly one counterparty pool* have zero net delta for both A and B?

That predicate is testable on the transaction-level flow graph. It is not testable on any cluster. The code cannot approximate it by trying harder.

### F4. Mint/burn semantics are smuggled in, then cherry-picked.

The architecture doc swears L4 is "pure topology." The code smuggles semantics twice:

- A mint is defined as `from == 0x0`. That's a **chain-level semantic**, not protocol-specific — fine. But by elevating this to a motif (`MintAgainstAsset`), you assert that a mint is categorically different from a transfer. That assertion is true for lending/vault shares but false for wrapped ETH. A `WETH.deposit()` produces `from=0x0 → to=user (WETH)` plus `user → WETH contract (ETH)`. Topologically it's identical to a vault share mint. Economically it's an **identity** (ETH and WETH are the same asset — nothing is created). The current code cannot tell these apart, so it treats them as identical, then downstream L5 grammar struggles to distinguish a "deposit" from a "wrap" because the information is already destroyed.

- `mint_causal_distance` requires the mint's `emitter_storage_owner == counterparty` (line 24 of `mint.rs`). That is the literal assertion "the contract being deposited into is the contract that minted the receipt." That's not topology. That's **protocol expectation**. It happens to be true for aTokens, cTokens, LP tokens, and yvTokens — because those protocols designed themselves that way. It is *false* for Compound III (cUSDCv3 is minted by the comet, but depositors deposit into the comet and might receive cUSDCv3 from a different facet in a Diamond Proxy). It's false for any future protocol that separates mint authority from deposit venue. You've baked "contracts look like Aave" into your topology layer.

### F5. `AmbiguousFlow` is a diagnostic for the engine, not the transaction.

`build_ambiguous_flow` ranks ambiguity reasons in `classify_ambiguity`: `CrossClusterFragmentation`, `ReentrantHookCollision`, `StructuralGap`, `RouterCollapse`, `MultipleCounterparties`, `MintBurnCoexistence`, `StandaloneMintBurn`, `HiddenAccounting`, `OverlappingAssets`, `ActorNormTie`, `Other`. Read that list again. Every single one of those is **a failure of the engine to model what is happening**, not a property of the transaction.

- "MultipleCounterparties" means "I've picked the wrong primary and now there are multiple parties."
- "StructuralGap" means "I made a cluster that has no transfers, and I don't know why."
- "RouterCollapse" means "a router is present and I don't understand routers."
- "OverlappingAssets" means "I expected a clean input/output asset partition and didn't get one."
- "HiddenAccounting" means "my cluster-local balance equation doesn't close."
- "ActorNormTie" means "my heuristic for picking primary has two candidates."

None of these are ambiguous in the transaction; they are ambiguous in the engine's **model** of the transaction. Encoding your own confusion into the output as categorical diagnostics is worse than outputting nothing, because it *looks* like information to a consumer. It isn't.

### F6. Determinism is confused with correctness.

§4 of the arch doc demands byte-identical output for the same input. Every invariant is phrased in terms of reproducibility. None of them say the output must be *correct*. A bit-reproducibly wrong labeller is still wrong; determinism is a hygiene property, not an epistemic one. Your property-test suite will be green on the day your motif output is unusable, and that's what the debug output is already showing.

### F7. The L4.5 recovery BFS does not actually recover swaps across siblings.

`run_l4_5_recovery` iterates `outflow_only` and `inflow_only` clusters, then BFS's `causal_successors`. `causal_successors` is fed by any edge including `AssetHandoff` (good — this was the Claude/Gemini fix). But the `intermediates_clean` predicate requires *every intermediate cluster on the path* to have `economic_exchange_flow_count == 0`. That is a tautologically wrong predicate: asset-handoff paths by their nature pass through clusters where the asset *moves* (that's what handoff means). If no economic flow is allowed on intermediates, the only paths that qualify are FrameContains-only ancestral/descendant chains — i.e., the only paths that can match are essentially parent-child, which is exactly the case L4.5 was supposed to generalize beyond. So the "recovery" is a no-op on every non-trivial transaction. I can prove this on the routed-swap trace: there are zero recovered BinaryExchanges, and the two sibling legs (WETH-out in cluster 4, USDC-in in cluster 5, cluster 1 between them) never match because cluster 1 has 3 flows.

### F8. `RoundTrip` pretends counterparty stability; it's actually checking addresses in the wrong role.

In `detect_round_trips`, the key for grouping flows is `(actor_key, counterparty, asset)` where `counterparty = t.from_storage_owner()` for inflows and `t.to_storage_owner()` for outflows. In a router-intermediated flashloan, the flashloan provider is the direct counterparty of the **router**, not the user (under the current primary model). So the key binds under `(router, balancer, WETH)`. Fine when primary is router. With the recent fix preferring root_eoa when in-cluster, the flashloan's receive leg might have primary=router (EOA absent) while the interior swap clusters have primary=EOA (EOA present). Now the RoundTrip grouping breaks across clusters because actor_key differs between entry and exit. The fix (line 237-241 of `round_trip.rs`) `actor_key = if view.actor_set.is_intermediated { root_eoa } else { primary }` only works when *every* relevant cluster is marked is_intermediated the same way. It won't be.

### F9. PassThrough is emitted as a supplementary motif, not as an alternative to LinearTransfer.

`try_pass_through_all` runs *after* BinaryExchange/MintAgainstAsset/BurnForAsset/MultiAsset are tried and *in parallel with* them (always appended, not exclusive). The result is that a router-intermediated leg can simultaneously emit `LinearTransfer` (because there's only one from_primary) *and* `PassThrough` (because the through-path exists). That's duplicate attribution of the same transfer refs to two different motifs. `finalize_motifs` sorts and deduplicates *by (discriminant, cluster_id)* but doesn't de-overlap by transfer_ref coverage. The consumer gets both motifs and has no way to know which is authoritative.

### F10. There is no L5, in spite of the doc.

The arch doc specifies a grammar composer (`GrammarReport`, `GrammarMatch`, `GrammarPattern`, `Confidence`) with constraint-satisfaction matching. None of that exists in the code. `src/motifs/mod.rs` returns `Vec<TopologicalMotif>` and that's the final output. Grammar composition — the ONLY place where "multi-hop swap," "cyclic swap," "round-trip envelope" would be recognized — is a doc that was never built. So even when L4 emits correct motifs for each leg, the composition layer that turns them into something a user can read doesn't exist. This is not a bug, it's a missing product.

---

# 2. Root-Cause Analysis

The failures above are not independent. They all descend from one architectural confusion and three resulting subordinate confusions.

### The primary confusion: trace topology ≠ economic topology.

The call tree is the record of *control flow*. Economics is the record of *value flow*. In the EVM these are distinct objects with distinct edges:

- **Control-flow edges**: `parent_frame → child_frame` (push/pop of the call stack). Forms a tree. Linearized as `frame_index`.
- **Value-flow edges**: `from_address → to_address` for each `Transfer`. Forms a DAG (potentially cyclic if the same pair trades back and forth). Not a tree.

Clustering by `trace_path_prefix` groups frames by the *control-flow* tree. It is a perfectly good partition of the control tree. It is *accidentally* also a partition of transfers (each transfer has a `frame_index`, so it belongs to the cluster whose frame span contains its frame). But this induced partition of transfers has no guarantee of economic coherence.

All six audits independently discovered this and named it something — "execution graph vs economic graph" (Gemini), "frame-geographic not flow-geographic" (Kimi), "cluster = execution slice assumption is wrong" (ChatGPT). Every one of them stopped one level short of the conclusion: **the value-flow DAG is the primary object for motif detection; the call tree is a secondary attribute of each transfer**. The engine currently inverts that priority.

### Subordinate confusion A: "actor" conflates four roles.

The code has fields `primary`, `execution_hub`, `root_eoa`, `initiator`, `hub`, `is_intermediated`. Inspect what they mean:

| Code field | What it actually is | What it should be called |
|---|---|---|
| `root_eoa` | `tx.from` | **Actor** (fine) |
| `initiator` | First non-ZERO `from` in cluster's transfers | (a derived, per-cluster thing) |
| `hub` | Most-frequent endpoint in cluster | Per-cluster throughput centroid |
| `execution_hub` | Max-L1-norm address in cluster | Same as hub but weighted |
| `primary` | `root_eoa` if in cluster, else `execution_hub` | (confused mixture) |
| `is_intermediated` | `primary != root_eoa` | Always `true` for any non-trivial tx |

This is six variables encoding two things badly: "who is the transaction's actor" (a scalar property of the whole tx) and "which address is central to this sub-section" (a per-region centrality measure). `primary` flip-flops between them. Downstream motif detectors are built on a variable whose meaning changes per cluster.

### Subordinate confusion B: cluster-local balance assumptions.

Every detector asks questions like `from_primary.len() == 1` and `to_primary.is_empty()`. These are cluster-local balance assertions. They presume that the motif is *contained* in the cluster. The real invariants of the motifs are **transaction-global**:

- BinaryExchange: user's net delta is (−X, +Y), pool's net delta is (+X, −Y), all other addresses' net deltas are 0.
- MintAgainstAsset: user's net delta is (−X, +shareToken), contract's net delta is (+X, 0), shareToken's `totalSupply` delta is +amount_minted.
- RoundTrip: user's net delta in asset A is some signed `delta` (fee or rebate), the round-trip provider's net delta is `−delta`, interior addresses have any deltas they want.

None of these invariants say anything about cluster structure. They talk only about balance deltas aggregated over the whole transaction. The cluster decomposition is an *implementation convenience* for computing frame_index ordering; it is not an input to the motif predicate.

The engine has it backwards: it treats the cluster partition as authoritative and the balance invariant as incidental. Every detector encodes the cluster partition as a hard constraint (`view.from_primary.len() == 1`), then tries to recover when reality doesn't fit (L4.5). The fix is not to make recovery smarter; it's to stop pretending the cluster is the domain of the invariant.

### Subordinate confusion C: topology purity is religion, not epistemology.

The arch doc asserts, with the fervor of a monastic vow, that L4 must be protocol-agnostic. Per §3.4 it further asserts mint/burn detection is acceptable because `from == 0x0` is "chain-level semantic." That carve-out is correct but it stops there. Other chain-level semantics are equally fair game but never used:

- **Asset identity via emitter**: if a transfer's `emitter_storage_owner` is a known identity-wrapper (WETH contract), the transfer represents `ETH ↔ WETH` as an identity, not a swap.
- **EntryPoint is chain-spec**: EIP-4337 EntryPoint has a canonical bytecode. Recognizing it is no more "protocol-specific" than recognizing that `from == 0x0` is a mint.
- **CREATE2 of a minimal-proxy clone**: bytecode prefix `363d3d373d3d3d363d73...` is spec, not protocol. If a cluster's frame target matches that, you can follow the delegation target for actual logic identity.

The doc conflates "protocol identity" (Aave, Uniswap) with "chain semantics" (WETH is the canonical wrapper, EntryPoint is the canonical AA gateway). Purity about the first should not leak into willful blindness about the second. The engine *could* be chain-spec-aware without being protocol-aware. It currently is neither, which is why WETH wraps keep tripping it up.

---

# 3. Real-World Mismatch Examples

Let me pick five real on-chain patterns and trace exactly what the engine will produce vs. what should be produced. I'm using only things that can be verified on Etherscan for anyone following along.

### Example A — Uniswap Universal Router swap: ETH → USDC

This is literally your first debug sample (`0xbe939...`). The user sent 0.0024 ETH and received 5297 USDC. Real control-flow (simplified):

```
[0] EOA → UniversalRouter          (value=ETH)
[1]   Router → WETH9.deposit       (value=ETH)          // ETH → WETH wrap
[2]     WETH9 emits Transfer(0x0, Router, ETH_amount)
[3]   Router → UniswapV3Pool.swap  (callback=Router)
[4]     Pool → Router (USDC)       // output delivered first
[5]     Pool.callback              (Router must pay WETH)
[6]       Router → Pool (WETH)     // callback payment
[7]   Router → EOA (USDC)          // sweep/finalize
```

The economic motif is **trivial**: user's delta is `(−ETH:0.0024, +USDC:5297)`; Router's delta is `(0, 0, 0)`; WETH9's delta is `(+ETH:0.0024, +WETH:0, +share_supply:+0.0024)` (i.e., minted a receipt matching deposited principal); Pool's delta is `(+WETH:0.0024, −USDC:5297, ±internal fee)`.

From the transaction-level perspective, this is a single `BinaryExchange(ETH→USDC)` with counterparty = Pool (the pool is the only party whose *asset delta* looks like a market maker's). The WETH9 contract is an **identity wrapper**: its only balance effect is `deposited_eth == minted_weth` (tautology by construction of WETH).

What the engine produces: **7–10 motifs across 10 clusters, mostly `AmbiguousFlow` and `LinearTransfer`**. No `BinaryExchange`. No acknowledgement that the user did a swap. A human reader of the output cannot tell that a swap happened from the motifs alone.

The real question the engine should be answering is: *what was the user's net delta vector, and what is the minimal set of motifs that explains it?* That question is transaction-global, not per-cluster.

### Example B — 1inch aggregated swap: WETH → USDT through 3 pools

1inch router splits one input into several parallel pool swaps and aggregates outputs. Control flow:

```
EOA → 1inch_v5_Router
  Router → Uniswap_V3_pool_A (WETH → USDT, partial)
  Router → Curve_pool_B      (WETH → USDT, partial)
  Router → PancakeV3_pool_C  (WETH → USDT, partial)
  Router → EOA (USDT sum)
```

Economic reality: one `BinaryExchange(WETH→USDT)` with *three* counterparties (pools A, B, C), plus zero-delta pass-through behavior for the router. Or more precisely: a `MultiHopSplit` consisting of three parallel partial `BinaryExchange`s that *merge* at the router.

What the engine produces:
- Each pool call is its own cluster → three `LinearTransfer` for the WETH-out legs.
- The USDT-in legs arrive back at the router in separate clusters → three `LinearTransfer` for those.
- Router-to-EOA is a `LinearTransfer`.
- At least one cluster is labeled `RouterCollapse` because `cp_count > 3`.
- No aggregate semantics are emitted.

What should be produced: one `BinaryExchange(WETH:→USDT:, counterparties={A,B,C})` with a note that it is split-routed. The invariant that qualifies it: user's net delta is (−WETH, +USDT); the router has zero delta; pools A/B/C collectively have `(+WETH, −USDT)` with partition summing to user's amount.

### Example C — Balancer flashloan + sandwich-arb (single-tx, your second sample)

This is the 95-cluster monster. The actor flashloans WETH from Balancer, does 2+ swaps across pools, returns WETH to Balancer with a premium, and pockets the net profit in some other asset. Economic reality:

- One `RoundTrip(asset=WETH, counterparty=Balancer, delta=+fee)` — the flashloan.
- Two or more `BinaryExchange`s inside the round-trip interior.
- One `LinearTransfer` at the end that moves profit from the bot-contract to the searcher's EOA.

What the engine currently produces: ~85 `AmbiguousFlow`s, 5–10 `LinearTransfer`s, *one* `RoundTrip` (possibly correctly identifying the flashloan, though its `interior_cluster_count` is an opaque integer and doesn't list what happened inside). The interior swaps are completely lost. The profit transfer is labeled correctly but orphaned.

What should be produced: the `RoundTrip` envelope plus the enclosed motifs, linked causally. The output should reconstruct the **intent skeleton**: "borrow W, trade W→X→W, repay W+fee, extract X→EOA."

### Example D — Aave V3 self-liquidation via flashloan

User has a position: borrowed USDT against WETH collateral. Wants to close it without funding the USDT themselves. They flashloan USDT, repay the Aave debt (burning their aave-debt-USDT token, unlocking their collateral), withdraw WETH collateral, swap enough WETH → USDT on Uniswap to repay the flashloan, keep the rest as WETH.

Economic motifs that should be emitted:

- `RoundTrip(USDT, Balancer, delta=+fee)` — the flashloan.
- `BurnForAsset(burned=aave_debt_USDT, received=(virtual)unlock, counterparty=Aave)` — the repay (debt-token burn).
- `BurnForAsset(burned=aave_collateral_aWETH, received=WETH, counterparty=Aave)` — the withdraw.
- `BinaryExchange(WETH→USDT, counterparty=UniswapPool)` — the swap back.
- Net actor delta: `(−USDT:0, +WETH:some_amount, −aWETH:all, −debt_USDT:all)`.

What the engine currently produces: a flock of `LinearTransfer`s, two `AmbiguousFlow(MintBurnCoexistence)` (because repayment and withdrawal both have burns), maybe one `BurnForAsset` for the debt burn if the topology cooperated, and a `RoundTrip` for the flashloan. The causal connection between the debt-burn and the collateral-withdraw is never emitted, so a user cannot distinguish "self-liquidation via flash" from "some random thing involving Aave."

### Example E — EIP-4337 UserOp: gasless swap via AA wallet with a Paymaster

```
Bundler_EOA → EntryPoint.handleOps([userOp])
  EntryPoint → Paymaster.validatePaymasterUserOp
  EntryPoint → UserSCW.validateUserOp
  EntryPoint → UserSCW.execute(callData)
    UserSCW → UniversalRouter (ETH→USDC swap)
  EntryPoint → refunds gas to Paymaster
  EntryPoint → Bundler_EOA (refund)
```

Who is the "actor" here? It is **not** `tx.from` (the bundler). The actor is the signer of the UserOperation (the `sender` field of the UserOp, i.e., the smart-contract wallet address). That address is structurally identifiable *from the EntryPoint log signature* and the call-graph position — it's the first argument of `handleOps`. That's chain-spec information.

What the engine produces: `root_eoa = tx.from = bundler`, which is nonsense from a user-behavior standpoint. All motifs attributed to the bundler. The actual user's swap is invisible. Paymaster gas attribution is not even attempted.

What should be produced: `actor = userOp.sender`, `paymaster = userOp.paymaster_or_0`, `operator = bundler`. The swap's motif is attributed to the SCW. Gas attribution flows to the paymaster if `paymaster_or_0 != 0`. These are structural facts about EntryPoint, not about any specific protocol.

---

# 4. Redesigned Architecture

The changes below are deliberately not incremental. The audits already proposed the incremental path. I'm proposing the correct path. Do the incremental patches first by all means, but the incremental patches don't *lead* to this design — they lead to a permanently patched heap.

## 4.1 The right primitive: the Transaction-Local Value Flow DAG (TVFG)

The domain object of motif detection is the **Transaction-local Value Flow DAG**, not the cluster graph. The TVFG is defined as follows.

**Nodes.** One per **canonical address** in the transaction. A canonical address is an address with an identity projection applied (see §4.3). The ZERO address is a node labeled `mint_sink` when it appears as `from` and `burn_sink` when it appears as `to`. These are *two* logical nodes (they represent asset creation vs destruction); some transfers will connect them but that's an identity operator, not a normal path.

**Edges.** One per `CanonicalTransfer`, labeled with `(asset, amount, frame_index, is_mint, is_burn)`. Edges are directed `from → to`. Parallel edges are allowed (the same pair can transfer the same asset twice at different frame indices).

**Order.** Edges carry `frame_index`. The DAG is traversable in `frame_index` order. *Topological order of the DAG is not required to match frame-index order* — this is the key difference from the current approach. Two edges `A → B` and `B → A` at adjacent frame_indices form a degree-2 cycle in the undirected graph; the current engine cannot represent this at all without splitting into clusters. The TVFG represents it as two edges with an order.

**Roles.** Each node has an inferred **role** based on its per-asset net delta vector across the transaction:

- **Actor**: non-zero net delta in ≥1 asset. Typically user, SCW, liquidator, searcher bot.
- **Conduit**: zero net delta in all assets, degree ≥ 2 (money passes through). Typically routers, multicalls, proxy helpers, Permit2.
- **Counterparty**: non-zero net delta of opposite sign to an actor on the same asset. Typically pools, lending protocols, vaults.
- **Sink/Source**: non-zero net delta of only one sign. Fee recipients (sink for protocol fees), inflators (source for rebase rewards), `0x0` (source for mints, sink for burns).
- **Identity**: mints exactly what it receives, burns exactly what it releases, by asset (not necessarily by address). WETH9 is the prototype. A lossless wrapper. Detected structurally: a contract whose per-asset net delta is zero but whose minted+burned supply delta matches the inflow-outflow.

These roles are computed once per transaction by aggregating all transfers — *no clustering required*. The computation is O(E) where E is the edge count.

A motif, in this model, is a **subgraph predicate over the TVFG**. For example:

> `BinaryExchange(actor A, counterparty P, asset_in X, asset_out Y)` holds iff:
> - A's role is Actor.
> - A's per-asset delta is `(−x of X, +y of Y)` exactly (other asset deltas = 0).
> - P's role is Counterparty.
> - P's per-asset delta is `(+x of X, −y of Y)` exactly.
> - Every other node on any path from A to P (ignoring mint/burn sinks) has role Conduit (zero net delta in both X and Y).
> - At least one path exists `A → P` in asset X and one path `P → A` in asset Y (possibly via identity wrappers).

This predicate is testable directly on the TVFG. It doesn't care where cluster boundaries are. It doesn't care how many routers the transfer bounced through. It is the **topological invariant** of a swap, free of heuristics.

## 4.2 The layer reshuffle

Here's what L1–L7 should actually be:

| Layer | Role | Input | Output |
|---|---|---|---|
| L1 | Canonical transfers (as today, sealed). | RPC trace | `Vec<CanonicalTransfer>` |
| L2 | Enrichment + chain-spec classification (WETH-ish, EntryPoint, Multicall). | L1 | `Vec<EnrichedTransfer>` + `ChainSpecTags` |
| L3 | **TVFG construction**. Not clusters. | L2 | `TVFG` + `RoleAssignment` |
| L3′ | Cluster tree (optional, for gas/order, not authoritative). | L2 | `ClusterTree` (diagnostic only) |
| L4 | **Motif predicates over TVFG**. | L3 | `Vec<TopologicalMotif>` |
| L5 | Grammar composer. | L4 | `GrammarReport` |
| L6 | Vector profile. | L4 + L5 + L7 | `TransactionProfile` |
| L7 | Economic attribution. | L1 + L4 | `EconomicSummary` |

The cluster tree is **demoted** to a diagnostic/forensic artifact. It's still built (you need frame-index ordering and gas attribution), but motif detection does not consume it as a partition. It is available as a side channel for explainability ("this motif is backed by transfers in frames 33–48") but is not the substrate.

This is the **only** change that stops the cluster-fragmentation cascade at the source. Every other proposed fix — FlowSlice layers, improved L4.5, "economic continuity grouping" — is an attempt to repair the partition rather than bypass it. They will keep accreting complexity. The TVFG approach makes the partition issue *irrelevant*: L4 doesn't see clusters at all.

## 4.3 Identity projection & canonical addresses

The address you store in a TVFG node is **not** the raw EVM address. It's the canonical address after two projections:

### Projection 1 — Delegatecall → storage owner.

Already half-done in `EnrichedTransfer::storage_owner`. When code at `A` is delegatecalled from `B`, logs emitted by `A`'s code are actually emitted in `B`'s storage. For ERC-20 state, the storage owner is authoritative. Keep the existing rule: use `storage_owner` in the TVFG, not the frame `to`.

### Projection 2 — Identity wrapper collapse.

An **identity wrapper** is a contract whose per-asset net delta is zero *and* whose mint/burn activity matches its inflow/outflow in a 1:1 identity relation. WETH9 is the archetype. The detection is purely structural at the TVFG level:

```text
For each candidate address C:
  Let in_native  = Σ(incoming transfers of native ETH to C)
  Let out_native = Σ(outgoing transfers of native ETH from C)
  Let in_token   = Σ(incoming transfers of ERC-20 whose token_address == C)
  Let out_token  = Σ(outgoing transfers of ERC-20 whose token_address == C)
  Let mints      = Σ(mint transfers whose token_address == C)
  Let burns      = Σ(burn transfers whose token_address == C)

  Identity condition:
    in_native  − out_native  == 0
    in_token   − out_token   == 0
    (in_native − out_native) + mints − burns == 0     // net ETH stored == net supply
    AND the token is an ERC-20 whose code matches the WETH pattern (bytecode family) OR
    AND the token's chain-level spec tag == WrappedNative
```

Bytecode-family check is a chain-level fingerprint, not protocol identity. WETH9 has one canonical bytecode hash; so do the WETH-style wrappers on L2s (wNATIVE on Polygon, etc.). Recognizing this family is equivalent to recognizing EntryPoint — chain-spec, not protocol.

**What to do when detected.** Collapse the wrapper node in the TVFG: replace every `(user → WETH, native_eth)` + `(WETH → user, WETH)` pair with a single **identity edge** `user → user, asset = NativeEth` for routing purposes, keeping a forensic `IdentityApplied(WETH9, via=…)` annotation. The economic substance — the user converted ETH form — is preserved as metadata but doesn't count as a *motif*. It makes the user's actual swap visible as a single `BinaryExchange(NativeEth → USDC)` instead of disappearing into a mint/consume dance.

Users who care about "the user wrapped ETH" can read it from the identity annotations. But for motif-counting purposes (behavioral classification), the wrap is invisible — exactly as it should be, because it's an implementation detail of the EVM, not a user action.

### Projection 3 — Router → actor attribution for AA.

If L2 detects an EntryPoint call (chain-spec, structural: top frame is EntryPoint sighash, UserOperationEvent log emitted), then:

- The `actor` of the transaction is `userOp.sender` (extracted from UserOperationEvent log), not `tx.from`.
- `tx.from` is tagged as `bundler` (a Conduit role).
- If `userOp.paymaster != 0`, paymaster is tagged as `gas_payer` for L7.

Again, this is chain-spec, not protocol — EIP-4337's EntryPoint is a standard, not an individual app.

## 4.4 Role-based motif predicates (L4 rewrite)

With TVFG and roles in hand, motif detection becomes a set of **graph-predicate queries**, not imperative pattern-matchers. Here is the full set, expressed as predicates over the TVFG:

**`BinaryExchange(A, P, X, Y)`** — see §4.1 above.

**`MultiAssetExchange(A, P, Xs, Ys)`** — generalize: `A`'s delta is `(−xs, +ys)` where `xs` is a nonempty vector of (asset, amount) pairs and `ys` similarly; `P`'s delta is the sign-flipped complement; `Xs ∩ Ys = ∅`. Identical to BinaryExchange in structure, just higher cardinality.

**`MintAgainstAsset(A, P, X, Y)`** — `A`'s delta: `(−x of X, +y of Y)` where Y has `totalSupply` delta `+y` (i.e., Y's mints exceed burns by `y` in this tx), and those minted units all go to A. P is the contract whose call frame wrapped the mint (i.e., the mint's `emitter_storage_owner` *or its CREATE2 proxy factory*, normalized through delegatecall). Y ≠ X. The key addition: we check that Y's supply actually changed at `totalSupply` level (net mints − burns), not just that a mint event happened in the vicinity of a consume.

**`BurnForAsset(A, P, Y, X)`** — symmetric: A gives up Y (Y burned), receives X from P, Y's supply decreases by A's contribution.

**`ThirdPartyBurnRedemption(A, V, P, Y, X)`** — A is the actor, V is the victim (V ≠ A), P is the counterparty. V's net delta is `(−y of Y)` (Y is burned on V's behalf — Y has supply drop with V as the debited party). A's net delta is `(+x of X, −some_liquidation_input)`. P's delta balances the two. This is the liquidation/forced-unwind shape.

**`RoundTrip(A, P, X, delta)`** — A is an Actor, P is a Counterparty. A's delta on X is `−delta` (negative = premium paid; zero = Balancer-style; positive = rebate). There exists a frame-index-ordered path in X from P to A (the loan) and a later path from A to P (the repay), where both paths route only through Conduits (no other Actor/Counterparty touches X in this interval).

**`LinearTransfer(A, B, X, amount)`** — A's delta on X is `−amount`, B's delta is `+amount`, no reciprocation. A and B are both Actors or at least one is.

**`ConduitFlow(C, X, amount)`** — diagnostic motif: asset X flowed through conduit C with gross throughput `amount`. Not a behavioral motif; emitted for completeness so the sum over all motif `amount`s equals twice the gross flow (one for each endpoint). *Only emitted if the consumer requests it.*

**`Identity(A, X → Y, amount)`** — A's net delta on X is `−amount`, on Y is `+amount`, and the path goes through an identified identity-wrapper contract. Example: `Identity(user, ETH → WETH, 2.4e15)`. This is the *cosmetic* version of a wrap; most analysts won't care; some will.

**`NoOp` (replaces most AmbiguousFlow)** — Clusters with zero transfers emit `NoOp(frame_span, reason = StaticRead | BalanceCheck | ImplementationDelegate)`. `reason` is derived structurally from the frame's opcode type (STATICCALL/DELEGATECALL with no transfer). Not a behavioral motif; just a placeholder so every frame is accounted for.

**`UnresolvedFlow`** (what AmbiguousFlow should be) — emitted only when the TVFG actor/counterparty role assignment is inconsistent with *any* motif predicate, *and* there is at least one non-zero delta unaccounted for. Contains: the set of nodes with non-zero residual delta, the asset and amount of each residual, and a `TopologySignature` hash for forensic comparison. It is **an engine error diagnostic**, and it must be rare. If UnresolvedFlow rate exceeds ~5% in regression, the engine is broken; treat it as a test failure.

Crucially: **`AmbiguityReason` goes from 12 variants to 1**. There is no "MultipleCounterparties" or "StructuralGap" or "OverlappingAssets"; those were symptoms of forcing motifs into cluster boundaries. In the TVFG model those situations simply resolve.

## 4.5 Grammar layer (L5) — actually built this time

With L4 producing a clean multiset of motifs tied to TVFG actors, L5's job is tractable:

```rust
pub struct Grammar {
    rules: Vec<GrammarRule>,
}

pub struct GrammarRule {
    name: &'static str,   // e.g. "ChainedSwap"
    arity: u8,
    predicate: fn(&[&TopologicalMotif]) -> bool,
}
```

The rules are:

- `ChainedSwap(k)`: k `BinaryExchange` motifs where actor matches across all and `asset_out_i == asset_in_{i+1}` for `i < k−1`.
- `CyclicSwap(k)`: as `ChainedSwap` but `asset_in_1 == asset_out_k`.
- `RoundTripEnvelope(interior_motifs)`: one `RoundTrip` + any non-empty set of motifs whose actor == round-trip actor and whose TVFG frame-index window is contained in `(round_trip.receive_frame, round_trip.return_frame)`.
- `FundedMintBurn`: `MintAgainstAsset(A, P, X→Y)` followed by `BurnForAsset(A, P, Y→X)` at a later frame index, same actor, same counterparty. (Opened and closed a claim.)
- `StackedMint`: two or more `MintAgainstAsset(A, P, X, Y)` with distinct X but same Y, same A, same P. (Additional collateral deposited into same position.)
- `SplitRoutedExchange`: multiple `BinaryExchange(A, P_i, X, Y)` with same actor, same input/output asset, different counterparties. (Aggregator split route.)
- `AtomicMultiIntent`: any set of ≥ 2 motifs where no rule above covers the full set. The *catch-all*. It's the motif multiset itself, intact.

Each rule emits a `GrammarMatch` with the bindings. A motif can appear in multiple matches (e.g., a `BinaryExchange` that is both in a `ChainedSwap` and in a `SplitRoutedExchange`). **Do not deduplicate matches.** The `GrammarReport` is the complete set of productions.

Constraint-satisfaction is overkill for this. A linear scan per rule suffices because the motif count per transaction is bounded in practice (rarely over ~50).

## 4.6 Profile layer (L6) — the *user-facing* output

L6 is the only layer that ever produces a user-readable string. Its output is a `TransactionProfile` as in the arch doc's §3.6, but populated from the *correct* L4/L5 outputs.

Key insight absent from the arch doc: **`BehaviorKind` should include both structural and behavioral tags**. The current `BehaviorKind` is a flat list of structural tags (`Swap`, `FlashFunded`, `CyclicFlow`). But the *consumer* (someone reading the output) usually wants one-more level of nameability.

Keep `BehaviorKind` structural. Add a *separate* `InferredIntent: Option<InferredIntent>` field that is derived from the (behaviors, grammar_matches, econ) tuple via a documented mapping table. The map is:

```text
{Swap} → Swap
{Swap, Swap, CyclicFlow} + pnl > 0 → CyclicArbitrage
{Swap, FlashFunded} + interior Swap → FlashSwap
{NetSupplyIncrease} alone → Deposit
{NetSupplyDecrease} alone → Withdraw
{NetSupplyIncrease + NetSupplyIncrease (debt)} → LeveragedDeposit
{ThirdPartyRedemption + Swap + FlashFunded} → FlashLiquidation
…
```

**The mapping table is a hard-coded Rust `match`.** It is not extensible by users. It is not probabilistic. A new entry requires a code change. That's *correct*: intent-naming is the place where the project takes editorial responsibility. Everything below it is structural and deterministic; the editorial layer is explicit. No one can mistake it for math.

`InferredIntent` is optional. If the match table has no entry for the observed `(behaviors, grammar_matches, econ)` triple, `InferredIntent = None`. The UI shows "complex transaction" or lists the behaviors. Never attempt fuzzy matching. Never invent names.

---

# 5. Concrete Implementation Changes

Here are the changes by file, with Rust signatures. I'll group them by which architectural change they belong to.

## 5.1 L3 — replace clustering-as-partition with TVFG-as-primary + cluster-as-diagnostic

Create a new module `src/value_flow/` with:

```rust
// src/value_flow/tvfg.rs
pub struct TransactionValueFlow {
    pub nodes: Vec<Node>,                  // one per canonical address
    pub edges: Vec<Edge>,                  // one per CanonicalTransfer
    pub by_address: HashMap<Address, NodeId>,
    pub roles: BTreeMap<NodeId, Role>,
    pub identities: BTreeMap<NodeId, IdentityKind>,   // WETH-family, etc.
    pub actor: NodeId,                      // the canonical actor (may be AA sender)
    pub operator: Option<NodeId>,           // tx.from if actor is AA sender
    pub gas_payer: NodeId,                  // actor, unless paymaster detected
}

pub struct Node {
    pub id: NodeId,
    pub canonical_address: Address,         // after delegatecall projection
    pub role: Role,
    pub delta: BTreeMap<AssetId, I256>,     // per-asset signed net delta over whole tx
}

pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: AssetId,
    pub amount: U256,
    pub frame_index: usize,
    pub mint: bool,
    pub burn: bool,
    pub transfer_ref: TransferRef,          // backlink to L1
}

pub enum Role {
    Actor, Counterparty, Conduit, Sink, Source, Identity,
}

pub enum IdentityKind {
    WrappedNative,             // WETH, WMATIC, etc.
    NotIdentity,
}
```

The builder is a single O(E + V·A) pass over transfers (E edges, V nodes, A assets):

```rust
pub fn build_tvfg(
    transfers: &[EnrichedTransfer],
    tx_context: &TxContext,          // tx.from, tx.to, EntryPoint detection, etc.
) -> TransactionValueFlow { … }
```

The role assignment is computed *after* all deltas are aggregated:

```rust
fn assign_roles(nodes: &mut BTreeMap<NodeId, Node>) {
    for node in nodes.values_mut() {
        let nonzero_deltas = node.delta.values().filter(|d| !d.is_zero()).count();
        node.role = match (nonzero_deltas, node.delta.values().map(|d| d.sign()).collect::<BTreeSet<_>>()) {
            (0, _) => Role::Conduit,                 // net zero → conduit
            (_, signs) if signs == &btreeset![Sign::Positive] => Role::Source,
            (_, signs) if signs == &btreeset![Sign::Negative] => Role::Sink,
            (1, _) => Role::Actor,                    // single net-nonzero asset → actor or counterparty
            (_, _) => Role::Counterparty,             // usual for pools: −X, +Y
        };
    }
    // Actor vs Counterparty refinement: the address equal to `tx_context.actor` is Actor.
    // Everything else with (−X, +Y) delta is Counterparty.
}
```

Identity detection is a separate pass:

```rust
fn detect_identities(tvfg: &mut TransactionValueFlow, transfers: &[EnrichedTransfer]) {
    for node in tvfg.nodes.iter_mut() {
        if node.delta.values().all(|d| d.is_zero())
            && is_wrapped_native_bytecode(node.canonical_address, …)
        {
            node.role = Role::Identity;
            tvfg.identities.insert(node.id, IdentityKind::WrappedNative);
        }
    }
}
```

`is_wrapped_native_bytecode` is chain-spec: match on the contract's `CODEHASH` against a known set of wrapped-native bytecode hashes (WETH9 on mainnet, WMATIC on Polygon, etc.). One `BTreeSet<B256>` per chain; small, static, hard-coded.

## 5.2 Keep the cluster tree, but strip its decision authority

`src/execution_graph/` stays; `Cluster` stays; `CausalEdge` stays. What changes:

- Remove the `ActorSet` from `ClusterView`.
- Repurpose `ClusterView` as a *diagnostic* struct tied to frame-index ranges and useful for gas/ordering.
- Remove `build_actor_set`, `actor_norm_tie`, `is_intermediated`, `primary_l1_norm`. These functions are structurally wrong (per §1-F2). They will have no callers after L4 rewrite.

Before deletion, verify no callers remain via `rg` (below) and remove the functions, *not* just deprecate them. Deprecation is how the wrong abstraction keeps finding its way back.

## 5.3 L4 — rewrite detectors as graph predicates

Replace `src/motifs/detectors/` entirely. New module structure:

```
src/motifs/
├── mod.rs
├── types.rs                  # TopologicalMotif, Role, AssetDelta, etc. (kept; schema-compatible)
├── predicates/
│   ├── mod.rs
│   ├── binary_exchange.rs    # query TVFG for BinaryExchange subgraphs
│   ├── multi_asset.rs        
│   ├── mint_against_asset.rs 
│   ├── burn_for_asset.rs     
│   ├── round_trip.rs         
│   ├── third_party_burn.rs   
│   ├── linear_transfer.rs    
│   ├── identity.rs           # Identity motif emission (from WrappedNative)
│   ├── no_op.rs              # zero-transfer cluster tagging (diagnostic)
│   └── unresolved.rs         # the new, strict UnresolvedFlow
```

Each predicate is a **pure function** `fn(&TVFG) -> Vec<Motif>`. It takes the whole TVFG (no clusters, no views). It emits all matches. Example:

```rust
// src/motifs/predicates/binary_exchange.rs
pub fn detect(tvfg: &TVFG) -> Vec<TopologicalMotif> {
    let mut out = Vec::new();
    for actor in tvfg.nodes.iter().filter(|n| n.role == Role::Actor) {
        // Actor's delta must be exactly one negative and one positive, both non-zero.
        let (negs, poss): (Vec<_>, Vec<_>) = actor.delta.iter()
            .filter(|(_, d)| !d.is_zero())
            .partition(|(_, d)| d.is_negative());
        if negs.len() != 1 || poss.len() != 1 { continue; }
        let (asset_in, amount_in)  = (*negs[0].0, negs[0].1.into_raw_abs());
        let (asset_out, amount_out) = (*poss[0].0, poss[0].1.into_raw_abs());

        // Find the unique counterparty: a node with delta = (+amount_in of asset_in, −amount_out of asset_out).
        let candidates: Vec<_> = tvfg.nodes.iter()
            .filter(|n| n.role == Role::Counterparty
                && n.delta.get(&asset_in)  == Some(&amount_in.as_i256())
                && n.delta.get(&asset_out) == Some(&(-amount_out.as_i256())))
            .collect();
        if candidates.len() != 1 { continue; }
        let counterparty = candidates[0];

        // Verify: every other node has zero delta in asset_in and asset_out.
        if tvfg.nodes.iter().any(|n| n.id != actor.id && n.id != counterparty.id &&
            (!n.delta.get(&asset_in).unwrap_or(&I256::ZERO).is_zero() ||
             !n.delta.get(&asset_out).unwrap_or(&I256::ZERO).is_zero()))
        {
            continue;
        }

        // Verify a frame-ordered path exists A → C on asset_in and C → A on asset_out (through Conduits/Identities only).
        if !path_exists_through_conduits(tvfg, actor.id, counterparty.id, asset_in) { continue; }
        if !path_exists_through_conduits(tvfg, counterparty.id, actor.id, asset_out) { continue; }

        out.push(TopologicalMotif::BinaryExchange {
            actor: actor.canonical_address,
            counterparty: counterparty.canonical_address,
            asset_in, asset_out, amount_in, amount_out,
            transfer_refs: collect_path_transfers(tvfg, actor.id, counterparty.id, asset_in, asset_out),
        });
    }
    out
}
```

Zero cluster references. Zero `from_primary.len() == 1`. The predicate is a one-to-one expression of the economic invariant from §4.1. Every motif detector follows this template.

The dispatch in `src/motifs/mod.rs` collapses to:

```rust
pub fn detect_motifs(tvfg: &TVFG) -> Vec<TopologicalMotif> {
    let mut motifs = Vec::new();
    motifs.extend(predicates::binary_exchange::detect(tvfg));
    motifs.extend(predicates::multi_asset::detect(tvfg));
    motifs.extend(predicates::mint_against_asset::detect(tvfg));
    motifs.extend(predicates::burn_for_asset::detect(tvfg));
    motifs.extend(predicates::third_party_burn::detect(tvfg));
    motifs.extend(predicates::round_trip::detect(tvfg));
    motifs.extend(predicates::linear_transfer::detect(tvfg));
    motifs.extend(predicates::identity::detect(tvfg));
    // UnresolvedFlow only emitted if after all the above, some Actor has residual nonzero delta.
    motifs.extend(predicates::unresolved::detect(tvfg, &motifs));
    finalize::canonicalize(motifs)
}
```

The `l4_5.rs` recovery module is **deleted**. It has no purpose in the new model.

## 5.4 Data structure: use small, honest types

A few language-level suggestions grounded in the Rust-specific failures I see:

**Replace per-cluster `BTreeSet<TransferRef>` churn with a single global `TransferRef → NodeId` table.** The current code builds several `BTreeMap<ClusterId, Vec<TransferRef>>` then iterates them nested. With a TVFG, everything is indexed off the edges vector (fast contiguous iteration) and a flat `HashMap<Address, NodeId>`. Expect a 3–5× throughput improvement on large traces.

**Make `I256` the domain of deltas, not `(U256, U256)` pairs.** Currently `flow_sums` uses `(U256, U256)` for incoming/outgoing and computes `abs_diff`. That's a needlessly lossy encoding (no sign). Use `alloy_primitives::I256` throughout. The `I256::checked_from_sign_and_abs` already in `round_trip.rs` is the right idiom.

**Don't store `ActorSet` on every motif.** Currently `actor_set` is cloned into every motif. With a TVFG, the actor is a scalar (`tvfg.actor`) and the counterparty is a NodeId. Motifs should carry `NodeId` references, and the TVFG is passed alongside for resolution. Saves a lot of `Clone` cost on transactions with hundreds of motifs.

**`TopologicalMotif` as an enum is fine; remove `discriminant()` and sort ordering.** Instead, derive `(Ord, Hash)` on the enum directly and let the compiler handle canonicalization. `discriminant()` as a u8 constant table is how ordering invariants rot.

**Delete `smallvec` for motif inputs.** `SmallVec<[L4TransferView<'a>; 4]>` was an optimization for cluster-bounded cases. With TVFG-global predicates, the fan-out can be 50+. A `Vec` is correct.

## 5.5 The `ProtocolHints` opacity should extend to L2 metadata

Currently `ProtocolHints` is hidden from L4; the *hint source* discriminator (`EventSignature`, `BytecodeFingerprint`) is also never used at L4. Good.

But `sighash: Option<[u8; 4]>` and `event_signature: Option<B256>` remain on `EnrichedTransfer` and the code *uses them for chain-spec detection* (WETH `deposit()` sighash, EntryPoint's `handleOps` sighash). This is where the arch doc contradicts itself: it says "never used as protocol identity," but chain-spec detection via sighash is exactly using them as protocol identity *for the chain*. The resolution: a separate `ChainSpecTag` enum, populated by L2 via a **closed, versioned whitelist**:

```rust
pub enum ChainSpecTag {
    WrappedNativeDeposit,      // sighash 0xd0e30db0 (WETH.deposit) + WETH-family bytecode
    WrappedNativeWithdraw,     // sighash 0x2e1a7d4d + WETH-family bytecode
    EntryPointHandleOps,       // sighash 0x1fad948c on EIP-4337 EntryPoint bytecode
    MulticallAggregate,        // sighash 0x252dba42 on Multicall/Multicall2/Multicall3 bytecode
    Permit2Signature,          // Permit2 canonical bytecode + known sighash
}
```

Everything else — Uniswap V2 `swap()`, Aave `flashLoan()`, Compound `mint()` — is **NOT** a chain-spec tag. Those stay in `ProtocolHints` and remain invisible to L4.

The whitelist is versioned (`ChainSpecTag::V1`, `::V2`) so that adding a new tag is a breaking change to the tag enum, not a silent extension. Without this discipline, the whitelist will accrete "the one more tag we need" entries until it's identity-as-classifier again.

## 5.6 Delete `AmbiguityReason`; keep only the residual-delta explanation.

Concrete file changes:

- Delete `AmbiguityReason::MultipleCounterparties`, `OverlappingAssets`, `MintBurnCoexistence`, `StandaloneMintBurn`, `ActorNormTie`, `CrossClusterFragmentation`, `HiddenAccounting`, `ReentrantHookCollision`, `RouterCollapse`, `StructuralGap`, `ExcessiveRoundTripCardinality`, `Other`.

- Replace with `UnresolvedFlow { residuals: Vec<(Address, AssetId, I256)>, topology_hash: B256 }`. If residuals are empty, the UnresolvedFlow shouldn't have been emitted (every delta is accounted for).

- Replace `src/motifs/detectors/ambiguous.rs` with a single predicate: after all other motifs run, compute residual nonzero deltas across all Actor nodes. If any remain, emit an `UnresolvedFlow` with the list. This is the engine's **apology**: "I couldn't explain this part." It should appear in < 5% of mainnet transactions; if it appears more, the engine is broken.

## 5.7 Deterministic iteration

`HashMap<TransferRef, ClusterId>` in `types.rs` is non-deterministic iteration order. Every place you iterate `HashMap` needs review. Use `BTreeMap` or sort. The determinism property in §4 cannot hold while there are `HashMap`s in the flow.

---

# 6. Correctness Definition & Validation Strategy

The arch doc talks about determinism and soundness but never says what it means for the engine to be *correct*. I'll define this operationally.

## 6.1 What "100% correct" would mean, and why you can't have it

Correctness for a motif engine has three sub-definitions:

**(a) Topological correctness.** For every transaction `tx`, the emitted motif multiset is a function only of `(tvfg(tx), chain_spec_tags)`. Given a fixed spec, the output is reproducible and unambiguous. *This is achievable.* It's the invariant-based predicate engine I described.

**(b) Intent correctness.** For every transaction, the emitted motifs describe the *intent of the sender*. *This is unachievable in principle.* The sender's intent is a mental state of a human/program outside the blockchain. An arbitrage that loses money was still intended as an arbitrage. A liquidation that happened accidentally (the liquidator botched it) was still structurally a liquidation. Intent cannot be recovered from traces.

**(c) Outcome correctness.** For every transaction, the emitted motifs plus L7's economic attribution describe the *realized financial effect* on each party. *This is achievable with price data*, subject to the constraint that "price" is oracle-defined. Different oracles will disagree and that's fine.

The engine should target (a) and (c). It should explicitly disavow (b). Marketing to non-technical users will want "intent" — resist. The `InferredIntent` field in L6 is the place for *editorial* intent-naming based on (a)+(c); it is named "Inferred" precisely to acknowledge it is a choice.

## 6.2 Invariants (what to property-test)

Every invariant below must be encoded as a `proptest` or `quickcheck` test. Each test produces a deterministic failure message pointing at the violated invariant:

**TVFG invariants (I-T1 through I-T7):**

- (I-T1) **Delta conservation.** For every asset A, `Σ(node.delta[A]) == 0` where the sum is over all non-mint/burn nodes. (Mints add supply; burns remove. So: `Σ_nodes delta[A] == total_mint[A] − total_burn[A]`.)
- (I-T2) **Edge coverage.** Every `Transfer` in L1 corresponds to exactly one Edge in TVFG, with identical `(from, to, asset, amount, frame_index)` after delegatecall projection.
- (I-T3) **Role assignment totality.** Every node has a Role.
- (I-T4) **Actor uniqueness.** There is exactly one node with `role = Actor` *and* `canonical_address == tx_context.actor`. (There can be many Actor-role nodes in multi-intent cases; the *canonical actor* is unique.)
- (I-T5) **Identity correctness.** Every Identity-role node has zero delta in every asset including the native asset it wraps.
- (I-T6) **Determinism.** `build_tvfg(transfers) == build_tvfg(transfers)` byte-identical. Run the builder twice; compare. Do this in CI on every build.
- (I-T7) **Input permutation invariance (up to frame order).** If `transfers'` is `transfers` reordered such that `frame_index` ordering is preserved, `build_tvfg(transfers) == build_tvfg(transfers')`.

**Motif invariants (I-M1 through I-M5):**

- (I-M1) **Soundness.** For every motif `m`, its predicate holds on the TVFG. Check by running the predicate function again on the outputs.
- (I-M2) **Coverage.** For every `Actor`-role node with nonzero delta, at least one motif references it in its `actor` field. If not, an `UnresolvedFlow` references it. No Actor's flow is silently dropped.
- (I-M3) **Motif-delta consistency.** The sum of per-asset amounts across all motifs attributed to an actor reconstructs the actor's TVFG delta. This is a strong conservation law: it fails if a motif double-counts or a transfer is attributed to the wrong motif.
- (I-M4) **Transfer-ref partition.** Every `TransferRef` appears in *at least one* motif's `transfer_refs`. *Not at most one*: overlapping motifs are allowed (a transfer that's part of both a BinaryExchange and a ConduitFlow is fine). But unreferenced transfers are a bug.
- (I-M5) **Counterparty roles.** In `BinaryExchange`, `MintAgainstAsset`, `BurnForAsset`, `ThirdPartyBurnRedemption`, `RoundTrip`: the motif's `counterparty` node has `Role::Counterparty` in the TVFG. Not Actor, not Conduit.

**Grammar invariants (I-G1 through I-G3):**

- (I-G1) **Soundness.** Every `GrammarMatch` satisfies its pattern's predicate.
- (I-G2) **Completeness.** For every input motif sequence that matches a pattern's predicate, the engine emits a corresponding `GrammarMatch`. Tested by hand-crafted fixtures.
- (I-G3) **Multiplicity.** A motif may appear in multiple matches. Conflicts are reported, not resolved.

## 6.3 The test corpus that *actually* measures correctness

Your `tests/live_integration.rs` is a start; it's not enough. You need a **labeled corpus**. This is the only way to measure progress.

Build three test suites:

**(A) Synthetic fixtures (50–100 transactions).** Handwritten TVFGs with known correct motifs. These are the predicate unit tests. They cover: direct swaps, routed swaps, aggregator splits, WETH wraps, flashloans, liquidations, AA transactions, FoT tokens, ERC-777 hooks. Pass rate must be 100%. Any regression is a build-blocker.

**(B) Golden live transactions (~500 tx hashes).** A curated set of mainnet txs spanning: Uniswap V2/V3/V4, Balancer, Curve, 1inch, 0x, Cowswap, Aave V2/V3, Compound V2/V3, MakerDAO, Yearn, Convex, Rocketpool, EigenLayer, L2 bridges, EIP-4337 wallets (Safe, Argent, Biconomy, Stackup, Alchemy). For each, a human-verified expected motif multiset. The engine must match on 95%+ of these. **The labeling is the hard part.** Budget 1 person-week for it; it's non-optional. Without labels you have no ground truth.

**(C) Regression snapshots (random 5,000 tx sample).** Run the engine on 5,000 random mainnet txs; snapshot the output. Any change to the engine re-runs the snapshot and surfaces diffs. This catches unexpected behavior changes. Use `insta` for snapshot testing. These transactions aren't hand-labeled; the goal is just stability and determinism.

Metrics to publish on each PR:

```
Coverage:        % of transactions with all transfers accounted for in motifs (target: 100%)
UnresolvedFlow:  % of transactions emitting ≥1 UnresolvedFlow (target: <5%)
Golden match:    % of golden txs matching expected multiset exactly (target: ≥95%)
Regression diff: count of transactions with motif changes vs previous snapshot (target: 0 unintended)
Determinism:    repeated-run byte-identical output (target: 100%)
```

These are the actual correctness KPIs. Every other metric is vanity.

## 6.4 What is impossible (and say so out loud)

- Intent discovery without a mind-reader. Already covered.
- Perfect price valuation. Oracles disagree; you pin one.
- Detection of value flows that never transfer (pure storage writes). ERC-20 `approve()` changes allowance without transferring; your engine doesn't see it. That's correct — allowance isn't a motif.
- MEV detection in a single-tx engine. The arch doc already removed this; keep it removed.
- Detecting malicious intent (rug pull, honeypot). Requires cross-tx, cross-contract, and time-series analysis; out of scope.

---

# Closing

A candid summary. Your architecture doc is clearer than 90% of what I've seen in this space and the six audits correctly identified the major failure modes. But all of them — and the doc itself — remain one level above the real problem. **The engine is not computing over the right object**. It's computing over the call-tree linearization. That linearization is a side effect of EVM execution mechanics; the object it should compute over is the transaction's value-flow DAG, reconstructed independently.

The incremental fixes (primary selection, structural_gap, counterparty threshold, L4.5 expansion, relaxed mint cardinality) will halve the `AmbiguousFlow` rate. They're worth doing. But they will not get you to a trustworthy engine, because they are still fighting the cluster partition. The cluster partition is the wrong ground truth. You'll keep patching and keep leaking semantics.

The correct move is to treat clusters as diagnostic and the TVFG as primary. L4 becomes a handful of predicate functions over the DAG. L5 becomes a linear pass over the motif multiset. L6 becomes a lookup table. Every detector shrinks by 5–10×. The 300-line `l4_5.rs` vanishes. The 12-variant `AmbiguityReason` shrinks to 1. And the engine becomes *explainable*: for any motif, you can point at the exact TVFG subgraph that satisfies its predicate and verify by hand.

One last thing. If you implement the incremental fixes first (sensible), **do not ship v2 of the architecture while those patches are in place and call it done**. The patches make the current design look functional enough that the pressure to do the TVFG rewrite evaporates. That's how architectures calcify into their wrong shapes. Either commit to the rewrite on a deadline or don't — halfway is worse than either.