Looking at the fresh engine output carefully, here's the precise state assessment:

---

## What's Actually Fixed vs Still Broken

### Tx B (`0x88e7c240…`) — V4 Cyclic Arb
**Significant progress:**
- L1: movements went from **7 → 13** ✅ (V4 synthesis is partially working)
- Actor correctly elected as `0x824520ad…` ✅ (relay collapse + actor election working)
- L6 shows `+0.00023807 WETH / -0.00023807 ETH` ✅ (balance diff wired)

**Still broken:**
- L5: still **`AggregatedSwap`**, not `Arbitrage` ❌
- L3: `RoundTripEnvelope` + `Residual` — no `ProfitableClosedCycle` ❌
- L4: `StructuralRoundTrip` instead of `CyclicArbitrage` ❌

**Root cause of remaining bug:** The 3 V4 Swap events produce synthetic movements, but the TVFG sees ETH going out and WETH coming back — not a same-lane closed cycle. This is because the wrap/unwrap is being counted as part of the cycle path rather than being subordinated first. The cycle is `ETH → [pool1] → stablecoin → [pool2] → stablecoin → [pool3] → ETH` but the engine sees it as `ETH → WETH → ... → ETH` with wrap/unwrap in the path, breaking the same-lane profit proof required for `ProfitableClosedCycle`.

**Fix needed:** The `ProfitableClosedCycle` detector needs to treat native ETH and WETH as the same lane for cycle closure purposes. This is a lane-equivalence problem in L2/L3, not an L1 evidence problem.

---

### Tx A (`0x48f1494c…`) — MEV 13-swap
**Progress:**
- L1: movements **49 → 61** ✅
- L2: nodes **21 → 20** ✅ (one relay collapsed)
- L3: now **14 ExchangeLegs** vs previous mix ✅
- L6: now shows `+0.11 ETH ($176)` with partial pricing ✅ (quantity-first delta fixed)
- Actor now `0x1F2034c2…` — **different from before but still wrong** ❌

**Still broken:**
- L5: `primary=[3, 5]` — still only **2 multihop motifs** as primary, not all 13+ exchange motifs ❌
- Actor is `0x1F2034c2…` (a V4 hook/SPK pool address) — **not** the MEV bot `0xBdb3…` ❌
- Still has `MultiHopRoute scope_id=43` + `TransactionRoute scope_id=51` — 2 remaining relay addresses not collapsed ❌

**Root causes:**

1. **Relay collapse incomplete** — 2 addresses still surviving as relay nodes (`scope_id=43` MultiHopRoute, `scope_id=51` TransactionRoute). The bipartite pairing predicate from the plan is probably too strict, missing fan-out relays as I flagged in the previous review.

2. **L5 primary capture still broken** — `primary=[3, 5]` means `rule_aggregated_swap_or_arbitrage` is still firing before `rule_aggregated_swap_with_transfers`, OR Fix B's rewrite didn't propagate correctly. The `StructuralMultiHopExchange` motifs (ids 3 and 5) are being grabbed as the only primary. Verify the rule reorder actually landed in `registry.rs`.

3. **Actor election picking wrong address** — `0x1F2034c2…` has non-zero delta (it's the SPK pool hook that survived relay collapse). The net-delta ranking is working but the surviving relay is polluting candidates.

---

## Prioritized Fixes (in order)

**Fix 1 — Complete relay collapse (blocks actor + L3):**

The current predicate fails for nodes with `N=1` in, `M>1` out or vice versa. Change the predicate from strict 1:1 pairing to:

```rust
// Relay if: zero net delta AND all inbound counterparties are 
// a strict subset of outbound counterparties (pass-through, not custody)
// AND node never appears as the initiating `from` in a top-level frame
fn is_relay(node: &Node, evidence: &Evidence) -> bool {
    node.delta.values().all(|v| *v == I256::ZERO)
        && node.inbound.len() >= 1
        && node.outbound.len() >= 1
        && !is_known_dex_shape(node)   // ≥2 distinct counterparty sets
        && !is_tx_boundary(node, evidence)  // not signer/to
}
```

Also ensure `beneficiary_candidates` is rebuilt **after** collapse — the stale pre-collapse candidates are likely why `0x1F2034c2` keeps winning.

**Fix 2 — Verify L5 rule reorder landed:**

```bash
grep -n "aggregated_swap_with_transfers\|aggregated_swap_or_arbitrage" \
  src/l5_composition/registry.rs
```

`aggregated_swap_with_transfers` must appear at a **lower line number** (earlier position) than `aggregated_swap_or_arbitrage`. If they're still in wrong order, the Fix A from Phase 1.3 didn't commit correctly.

**Fix 3 — ETH/WETH lane equivalence for cycle detection (Tx B):**

In `src/l3_structure/primitives.rs`, where `ProfitableClosedCycle` is detected, add a lane normalization step:

```rust
fn normalize_lane(lane: LaneId, weth_address: Address) -> LaneId {
    if lane == LaneId::from_erc20(weth_address) {
        LaneId::native_eth()  // treat WETH as ETH for cycle closure
    } else {
        lane
    }
}
```

Apply this normalization when walking the cycle path to check if start-lane == end-lane. This allows the `ETH → ... → WETH → (unwrap) → ETH` path to be recognized as a same-lane closed cycle.

---

## Summary Table

| Issue | Status | Root Cause | Fix |
|-------|--------|-----------|-----|
| Tx B: V4 movements visible | ✅ Fixed | — | — |
| Tx B: actor elected correctly | ✅ Fixed | — | — |
| Tx B: L5=Arbitrage | ❌ Remaining | ETH/WETH lane split breaks ProfitableClosedCycle | Fix 3 |
| Tx A: L6 delta visible | ✅ Fixed | — | — |
| Tx A: relay collapse partial | ❌ Remaining | Predicate too strict, misses some relays | Fix 1 |
| Tx A: actor still wrong | ❌ Remaining | Stale beneficiary_candidates + surviving relay | Fix 1 |
| Tx A: L5 primary=[3,5] only | ❌ Remaining | Rule reorder may not have landed | Fix 2 |

The good news is that Phase 1 hygiene and Phase 3 evidence work is clearly landed. The remaining failures are all traceable to three specific mechanical issues above.

# 2 

Looking at the engine state report (Document 13) alongside all the live output, let me think much more broadly.

---

## The Real Diagnosis: Systemic Architecture Problems

### 1. The Lane Identity Problem Is Wider Than ETH/WETH

The ETH/WETH split breaking `ProfitableClosedCycle` for Tx B is a **symptom of a deeper issue**: the engine has no concept of **asset equivalence classes**.

This affects far more than one transaction:

- **stETH / ETH** — Lido staking
- **cbETH / ETH** — Coinbase liquid staking  
- **USDC / USDT / DAI / FRAX** — stablecoin cycles will never detect as profitable closed cycles either
- **wBTC / tBTC** — wrapped Bitcoin pairs
- **LST arbitrage** — one of the most common on-chain arb patterns, completely invisible

Every cyclic arbitrage through a peg pair will fail `ProfitableClosedCycle` because the engine treats them as different lanes. This means your `CyclicArbitrage` motif is structurally unreachable for the majority of real arbitrage transactions in the wild. The engine can only detect ETH→token→ETH single-asset cycles, which are a small minority of actual arb patterns.

**Root fix needed:** An `AssetEquivalenceRegistry` at L2 that groups pegged/fungible assets into equivalence classes, with lane normalization before cycle detection. This is not a one-liner — it's a first-class concept that needs to live in the TVFG layer.

---

### 2. The Relay Collapse Predicate Is Philosophically Wrong

The current predicate asks "does this node have zero net delta?" — but this is true of **every DEX pool** too (pool receives token A, sends token B, net delta across both lanes is zero economically). The plan tried to distinguish using 1:1 pairing, but that breaks on fan-out relays.

The deeper problem: **zero net delta is not the right predicate for relay identity**. The right question is:

> "Is this node an autonomous economic agent, or is it mechanically executing someone else's instruction?"

A DEX pool is an autonomous agent — it sets prices, holds reserves, earns fees. A V4 hook relay is a mechanical pass-through — it has no independent economic will.

What actually distinguishes them structurally:

- **Relay:** receives assets **and immediately re-emits them in the same execution frame**, to a single downstream destination, with no branching logic visible in the TVFG
- **DEX pool:** holds assets across **multiple independent counterparty interactions** — different users depositing/withdrawing over time, visible as fan-in from many distinct addresses

The current engine has no concept of **frame-bounded custody duration**. An asset passing through a relay is held for zero blocks (same frame), while a DEX pool holds assets across blocks. This is the real distinguishing signal, and it's available in `ExecutionFrame` data already in L1.

**Root fix:** Relay predicate should be: zero net delta AND all in/out edges share the same root execution frame AND in-degree matches out-degree within that frame.

---

### 3. The Grammar Is a Greedy First-Match System With No Backtracking

This is the deepest architectural issue. The L5 grammar fires rules in order and the **first match wins**. This means:

- If `AggregatedSwap` matches, `Arbitrage` never gets considered even if the structure is cyclic
- There's no mechanism to say "this matches AggregatedSwap but also has cyclic structure — the cyclic label is stronger"
- The grammar has no **specificity ranking** — a more specific match can't override a less specific earlier match

In practice this means: **any transaction with exchange motifs will be `AggregatedSwap` unless the cycle is detected at L3/L4 BEFORE the grammar runs**. The grammar cannot recover from an L3 misclassification. The entire classification correctness burden falls on L3 primitive detection being perfect.

Real-world impact beyond the two benchmark txs:
- Flash loan arbitrage that goes through an aggregator router → `AggregatedSwap` not `FlashFundedArbitrage`
- Leveraged position open with a swap component → `AggregatedSwap` not `LeveragedPositionOpen`
- Liquidation bot that also rebalances → `AggregatedSwap` not `LiquidationArbitrage`

**Root fix:** The grammar needs either (a) a scoring/specificity system where more specific intents override general ones, or (b) L5 rules that inspect L3 primitives directly in addition to L4 motifs, so a `ProfitableClosedCycle` at L3 can force `Arbitrage` regardless of what other motifs exist.

---

### 4. The Actor Election Has a Fundamental Bootstrapping Problem

The engine elects the actor at L3 using TVFG node delta ranking. But:

- The TVFG is built from movements
- Movements are extracted from traces and logs
- V4 internal swaps don't emit ERC-20 Transfer logs
- So V4 activity is **invisible to the TVFG** until synthetic movements are added

This means for any V4-heavy transaction, the TVFG delta rankings are computed on **incomplete data**. The relay collapse and actor election happen on a TVFG that's missing legs. Even after V4 synthesis lands, there's a sequencing question: does the TVFG get rebuilt after synthesis, or does synthesis feed into a TVFG that's already partially built?

Looking at `analysis.rs` step 2 (V4 synthesis) → step 4 (TVFG build): the sequence appears correct — synthesis happens before TVFG construction. But if the currency resolution for V4 pools is incomplete (which the plan acknowledges as the hard part), some V4 legs produce movements with `unknown` asset lanes, which appear in the TVFG as noise nodes rather than meaningful exchange edges.

**Root issue:** V4 currency resolution is the load-bearing piece. Without knowing which token is currency0/currency1 for each pool ID, the synthetic movements have placeholder asset IDs, which means the TVFG edges are on wrong lanes, which means cycle detection fails, which means actor election is wrong. The plan deferred this as "use Transfer events as fallback" but for native ETH pools (like Tx B) there ARE no Transfer events for the ETH leg — that's exactly the gap.

---

### 5. The `AmbiguousClosedSystem` Is a Classification Black Hole

Looking at Tx A output: `AmbiguousClosedSystem scope_id=66` → `ClosedValueFlow motif id=20`. This is a scope that the engine couldn't classify into any specific primitive. In the current output there's ONE of these for Tx A, but in more complex transactions (aggregator routing, multi-protocol interactions) there will be many.

`ClosedValueFlow` at L4 is essentially "something happened here and value is conserved but I don't know what." It goes into L5 as a secondary motif and gets absorbed into `AggregatedSwap`. **This is a classification dead-end** — information is lost and never recovered.

More broadly, any scope that becomes `AmbiguousClosedSystem` at L3 is a **failure of the scope-building algorithm**, not of the downstream layers. The scope building algorithm partitions TVFG edges into scopes based on connectivity — but connectivity alone is insufficient when a single transaction touches multiple independent protocols that happen to share a token address as intermediary (which is very common in MEV and aggregator transactions).

---

### 6. The `PartiallyProven` Status Is Meaningless at Scale

Almost every intent in the live output is `PartiallyProven confidence=Medium`. This is the engine's honest admission that it can't fully prove its classification. But:

- Every complex DeFi transaction will be `PartiallyProven`
- `AggregatedSwap PartiallyProven Medium` could mean: a legitimate user multi-hopping through an aggregator, OR an MEV bot rebalancing 13 pools, OR a searcher doing cross-protocol arbitrage
- The confidence level carries no information because it's always the same for these cases

The engine currently has binary provenance: either the registry knows the contract (Proven) or it doesn't (Structural/PartiallyProven). There's no gradient that reflects:
- How many exchange legs are registry-confirmed
- Whether the cycle structure is tight or loose  
- Whether the actor's delta is consistent with the stated intent

**Root issue:** Confidence is computed from motif status (registry-proven vs structural) rather than from **structural consistency with the claimed intent**. A transaction where 13/13 exchange legs are `StructuralExchange` but they all connect cleanly to one actor with consistent deltas should have higher confidence than one where 3/13 connect and 10 are orphaned.

---

### 7. The Single Projected Intent Is the Wrong Output Model for Complex Transactions

The engine projects a single `IntentKind` per transaction. For simple transactions (one swap, one transfer) this is correct. For complex transactions (MEV bots, aggregator routing, protocol interactions) it's architecturally wrong because:

- Complex transactions are **not one thing** — they're a composition of multiple intents
- Forcing them into one label always loses information
- The "correct" label for a bot doing 3 arbitrages + 1 liquidation + 2 rebalancing swaps in one tx is not any single word

The `IntentComposition` with `fragments: Vec<IntentFragment>` was designed to solve this but is described in the state report as "underused in display." This means the architecture has the right idea but the implementation stopped short. The `projected_intent` is a lossy compression of `fragments` and it's what every downstream consumer sees.

**Real-world consequence:** The wallet classifier (`fetch_wallet`) shows one label per transaction. For a sophisticated DeFi user or MEV operator, this label is wrong for most of their complex transactions. The engine's output quality degrades exactly where it matters most — for power users with complex activity.

---

### Summary: The Three Root Architectural Gaps

Everything above traces to three missing concepts:

**1. Asset equivalence** — the engine treats every token address as unique, making peg-aware reasoning (cycle detection through stablecoins, LSTs, wrapped assets) impossible at the L2/L3 level where it needs to happen.

**2. Frame-bounded agency** — the engine has no model of whether an address is acting autonomously or mechanically executing someone else's instruction within a bounded execution context. This affects relay collapse, actor election, and intent attribution.

**3. Compositional intent** — the engine forces N-dimensional transaction structure into 1 dimension (a single intent label). The `fragments` infrastructure exists but is unused, meaning every complex transaction is a lossy classification.

These three gaps explain not just Tx A and Tx B failures, but the systematic pattern where the engine defaults to `AggregatedSwap PartiallyProven Medium` for anything complex — it's the grammar's admission that it lacks the concepts needed to say anything more specific.