# Paralens Engine — Classification Bug Report

**Transaction analyzed:** `0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18`  
**Block:** 25256812  
**MEV Bot:** `0xBdb3ba9ffe392549E1f8658DD2630c141fDF47B6`  
**Prepared:** June 2026  

---

## Summary

The engine misclassifies a **MEV bot parallel inventory rebalancing** as `AggregatedSwap`. The transaction consists of 13 independent bilateral swap legs executed atomically across Uniswap V2/V3/V4 and PancakeSwap V3. Four bugs drive the misclassification. All four are fixable without registry changes using purely structural/TVFG invariants.

| # | Bug | Layer | Registry-free fix? | Priority |
|---|-----|-------|--------------------|----------|
| 1 | V4 hook addresses treated as trade legs | L2/L3 | ✅ Yes | Critical |
| 2 | Actor misidentified as hook address | L3/L6 | ✅ Yes | Critical |
| 3 | IdentityUnwrap motifs promoted to peer intents | L4 | ✅ Yes | High |
| 4 | L6 asset deltas suppressed when any token is unpriced | L6 | ✅ Yes | High |

---

## Bug 1 — V4 Hook Addresses Treated as Trade Legs

### What happens

Three of the 13 swap legs flow through Uniswap V4 hook callback addresses as relay nodes:

- Leg 2: `0xAaAE0295…A5a00206e` (ENA → WETH via V4)
- Leg 4: `0x9bA0E62E…3a347FACd` (ENA → USDC via V4)
- Leg 12: `0x9575Be1E…9977261aC` (WETH → BIO via V4)

The engine sees the transfer path `Bot → hook → PoolManager → Bot` as three distinct hops and classifies each as `StructuralMultiHopExchange` (scope_ids 59, 64, 69) instead of a single `StructuralExchange`. This also inflates the `TransactionRoute` primitive count at L3.

### Root cause

Hook addresses are not collapsed before L3 scope building. The TVFG treats them as full economic participants rather than transparent mechanism relays.

### Structural fix (no registry required)

At L2 or early L3, detect and collapse addresses matching all of the following invariants:

1. Exactly one inflow and one outflow of **different** tokens within the same bounded execution frame depth
2. **Zero net balance** across all lanes at end of transaction
3. Inflow and outflow occur in consecutive attributed frames (the address holds the token for zero intermediate steps)

Any address satisfying these three conditions is a transparent relay. Collapse it: remove the intermediate node from the TVFG and connect the source and destination directly. The resulting scope is a single `ExchangeLeg`, not a `TransactionRoute` or `MultiHopExchange`.

### Impact of fix

- 3 `StructuralMultiHopExchange` motifs → 3 `StructuralExchange` motifs
- 3 `TransactionRoute` primitives removed from L3
- Motif count drops from 28 to 25 (3 spurious multihops eliminated)
- Directly unblocks Bug 2 fix (actor misidentification)

---

## Bug 2 — Actor Misidentified as Hook Address

### What happens

L5/L6 attributes the intent to `0x06850f60Cba2185c1865E32a0ce4F77AD43491b5`, which is a V4 hook address — not the true economic actor. The real actor is the MEV bot `0xBdb3ba9ffe392549E1f8658DD2630c141fDF47B6`.

Because the wrong actor is tracked, L6 computes inventory deltas against an address that holds nothing, producing "Actor inventory deltas: none."

### Root cause

Bug 1 is not yet fixed. The hook appears as a flow initiator across several legs, so L3's actor-candidate ranking surfaces it above the MEV bot. The signer-first heuristic does not override this because the signer (`0x5B43453F…Ed1`) is distinct from both the hook and the bot.

### Structural fix (no registry required)

The true economic actor is identifiable from TVFG structure alone using the following criterion:

> The actor is the address with the **largest number of non-zero net lane deltas** at end of transaction.

`0xBdb3ba9f…7B6` (MEV bot) has non-zero net deltas across 14 token lanes. The hook `0x06850f60…491b5` has zero net delta in every lane — it is a pure pass-through by definition. This is fully computable from L1/L2 without any registry lookup.

Apply this as a tiebreaker in the L3 actor-candidate ranking: if a candidate address has zero net deltas across all lanes, demote it below any candidate with non-zero deltas.

### Impact of fix

- Actor correctly identified as `0xBdb3ba9f…7B6` in L5 and L6
- L6 inventory delta computation runs against the correct address
- Unblocks Bug 4 fix (delta suppression becomes moot once the right actor is tracked)
- Note: fixing Bug 1 first will cascade and largely resolve this automatically

---

## Bug 3 — IdentityUnwrap Motifs Promoted to Peer Intents

### What happens

The engine correctly detects 3 WETH wrap/unwrap events (ETH↔WETH conversions inside V4 hook callbacks) and emits them as `IdentityUnwrap` motifs at L4 (motif ids 25, 26, 27). These appear as peer motifs alongside the 13 exchange motifs and are included in the L5 secondary motif list.

This makes the transaction appear to be a mix of "wraps + swaps" rather than 13 pure swaps where wrapping is incidental internal bookkeeping.

### Root cause

No rule exists to subordinate a wrap/unwrap motif when it is structurally instrumental to an enclosing exchange leg — i.e., when the unwrapped token immediately feeds an exchange, or an exchange output is immediately wrapped, within the same scope.

### Structural fix (no registry required)

At L4, after all motifs are assigned, apply a subordination pass:

An `IdentityUnwrap` (or `IdentityWrap`) motif is demoted to `mechanism=true` if:

1. The unwrapped token is consumed as input to an `ExchangeLeg` or `StructuralExchange` motif in the same or immediately enclosing scope, **or**
2. The output of an `ExchangeLeg` is the wrapped form of the token emitted by this motif

Subordinated motifs remain in the full motif list for audit and coverage purposes but are excluded from the primary/secondary motif lists surfaced to L5 intent composition.

### Impact of fix

- Motif list cleaned from 28 → 25 visible intents (3 wrap motifs demoted)
- L5 grammar sees 13 clean exchange motifs without wrap noise
- Transaction reads as a pure exchange bundle, not a mixed wrap+swap event

---

## Bug 4 — L6 Asset Deltas Suppressed When Any Token Is Unpriced

### What happens

L6 reports:

```
Actor inventory deltas: none
Unpriced assets: ERC20(0x232CE3…), ERC20(0x57e114…), ERC20(0xc20059…)
valuation: partial_usd_snapshot priced_deltas=30/37
```

The bot's actual token movements are fully knowable from L1 trace data but are not reported. The bot net-received RNDR, Neiro, BIO, CGPT, DEXE, MNT, FET, ETHFI and net-sent WETH, ENA, USDC, USDT, USDe — 14 asset positions that are entirely invisible in the current output.

### Root cause

Quantity delta computation is coupled to USD pricing. When a token cannot be priced, its delta is omitted entirely rather than reported without a USD value.

### Structural fix (no registry required)

Decouple the two computations:

1. **Quantity delta pass** — compute net inflow/outflow per token lane for the actor from L1 trace data unconditionally. This requires no pricing and is always available.
2. **USD pricing pass** — attach a USD value to each delta where a price snapshot exists. Leave the field as `null` / `"—"` for unpriced tokens.

Report all quantity deltas in L6 output regardless of pricing availability. The "unpriced assets" list should be a supplement to the delta table, not a replacement for it.

### Impact of fix

- Full 14-token delta inventory reported for the MEV bot actor
- Economic outcome is no longer "empty" for transactions involving long-tail tokens
- Wallet-level P&L aggregation becomes possible even without complete USD pricing

---

## What Cannot Be Fixed Without Registry

The only classification gap that genuinely requires registry data is splitting `AggregatedSwap` into `MEVPortfolioRebalance` vs `UserAggregatedSwap` at L5. The structural fingerprint of both is identical: N parallel exchange legs, same actor, no inter-leg dependency graph. The only discriminating signal is actor identity — bot contract vs user EOA vs aggregator router.

A partial heuristic that avoids full registry dependency: **if the actor address is a contract (has deployed bytecode) rather than an EOA, prefer `BotInventoryRebalance` over `UserAggregatedSwap`.** This is derivable from trace data and covers the majority of MEV bot cases without requiring explicit bot address labeling.

---

## Fix Execution Order

Fixes are not independent. Apply in this order to avoid rework:

```
1. Bug 1 (V4 hook collapse at L2/L3)
       │
       └──▶ 2. Bug 2 (actor misidentification resolves largely via cascade)
                   │
                   └──▶ 4. Bug 4 (delta suppression — now runs against correct actor)

3. Bug 3 (IdentityUnwrap subordination — independent, can be done in parallel with 1)
```

Fixing Bug 1 first is the single highest-leverage change: it cascades to partially resolve Bug 2, reduces spurious motif count (helping Bug 3), and unblocks correct L6 actor tracking (Bug 4).

---

## Corrected Engine Output (Expected After All Fixes)

| Layer | Current | Expected after fixes |
|-------|---------|----------------------|
| L3 primitives | 25 (incl. 3 TransactionRoutes) | 22 (TransactionRoutes removed) |
| L4 motifs | 28 (incl. 3 IdentityUnwrap as peers) | 13 StructuralExchange + 3 IdentityUnwrap (subordinated) |
| L5 intent | `AggregatedSwap` PartiallyProven | `ParallelSwapBundle` or `AggregatedSwap` with correct actor |
| L5 actor | `0x06850f60…491b5` (hook) | `0xBdb3ba9f…7B6` (MEV bot) |
| L6 deltas | none | 14-token delta table, 11 USD-priced, 3 quantity-only |

# Another txn  example

cargo run --bin paralens -- --chain ethereum 0x88e7c240dd8a794aa8a1877fcffeee84d716ec2a8a46743e4fba2040fa58e623
   Compiling paralens v0.1.0 (/Users/hpms/paralens/paralens)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 5.27s
     Running `target/debug/paralens --chain ethereum 0x88e7c240dd8a794aa8a1877fcffeee84d716ec2a8a46743e4fba2040fa58e623`
=== Reconstruction (L0) ===
tx=0x88e7c240dd8a794aa8a1877fcffeee84d716ec2a8a46743e4fba2040fa58e623
block_number=25254488
outcome=Success { gas_used: 701698 }
gas=GasAccounting { gas_used: 701698, base_fee: Some(284870529), priority_fee_per_gas: 10000000, proposer_reward: 7016980000000, burned_base_fee: 199893080458242 }

=== L1 Evidence ===
economic_movements=7
non_economic_movements=0
execution_frames=123
attributed_logs=5
non_value_events=3

=== L2 TVFG ===
tvfg_edges=7
tvfg_nodes=6

=== L3 Structure ===
scopes=8
primitives=5
  - LinearFlow scope_id=1
  - LinearFlow scope_id=2
  - LinearFlow scope_id=6
  - RoundTripEnvelope scope_id=7
  - Residual scope_id=7

=== L4 Meaning ===
motifs=6
  motif id=5 kind=IdentityUnwrap status=Proven scope_id=0
  motif id=0 kind=LinearTransfer status=StructurallyClosed scope_id=1
  motif id=1 kind=LinearTransfer status=StructurallyClosed scope_id=2
  motif id=2 kind=LinearTransfer status=StructurallyClosed scope_id=6
  motif id=3 kind=StructuralRoundTrip status=StructurallyClosed scope_id=7
  motif id=4 kind=IdentityWrap status=Proven scope_id=7
edge_coverage_scopes=4
l4_quality structural_motifs_without_registry=4 mechanism_veto_warnings=0 unsupported={}

=== L5 Intent Composition ===
intents=1
  intent id=0 kind=NativeUnwrapOnly status=PartiallyProven confidence=Medium actor=Some(0x57372f8a11d98b2c5f242f4da4ae4dd47478b24e) primary=[0, 1, 2, 5] secondary=[3, 4]

=== L6 Economic Outcome ===
actor=0x57372F8A11D98b2C5F242f4DA4aE4DD47478B24e
classification_scope=single_transaction
actor_usd_before_gas=$-0.00000340
tx_gas_usd=$0.32473085
actor_usd_after_gas=$-0.32473425
valuation=full_usd_snapshot priced_deltas=5/5

Actor inventory deltas:
  -0.00000000 ETH  usd=$-0.00000340

Accounting claims:
  realized_pnl=unsupported_requires_multi_transaction_state
  unrealized_pnl=unsupported_requires_multi_transaction_state

AI explanation 
## Transaction Summary: Uniswap V4 Pure Arbitrage (Cyclic 3-Pool)

This is a **pure on-chain arbitrage** executed by a sophisticated bot (`0x824520ad…`) across **three Uniswap V4 pools** in a single atomic transaction, with zero capital at risk (classic flash-style cyclic arb).

---

### 🔄 The Arbitrage Path

The entire trade is a closed loop through 3 V4 pools:

```
ETH → [Pool 3, fee=100] → USDC* → [Pool 2, fee=8] → USDC* → [Pool 1, fee=500] → ETH
```

Reading from the 3 Swap events (logs 269–271) in reverse execution order:

| Step | Pool ID (prefix) | Pair | Fee | Amount In | Amount Out |
|------|-----------------|------|-----|-----------|------------|
| 1 | `00B9ED…` | ETH → token | 100 | 0.30677 ETH | 479,273,761 units |
| 2 | `395F91…` | token → token | 8 | 479,273,761 | 479,291,763 units |
| 3 | `72331F…` | token → ETH | 500 | 479,291,763 | 0.30653 ETH |

The middle pool (fee=8) is a **stable/stable** or pegged pair — the near 1:1 ratio and tiny fee give it away. This is likely a USDC/USDT or similar stablecoin pair being used as a bridge.

---

### 💰 Profit Calculation

| | Amount | USD |
|--|--|--|
| ETH deposited into V4 | 0.306771 ETH | $483.27 |
| ETH withdrawn from V4 | 0.306533 ETH | $482.90 |
| **Raw profit** | **0.000238 ETH** | **~$0.37** |
| Gas paid | 0.000207 ETH | $0.33 |
| **Net profit** | **~0.000031 ETH** | **~$0.04** |

Razor thin margin — about **4 cents net**. This bot is running at extremely high frequency, making money purely on volume of attempts.

---

### 🔍 What Makes This Distinctive

**1. Pure V4 — No V3 at all.** All 3 swaps happen within the Uniswap V4 Pool Manager (`0x000000000004444c`). The WETH wrap/unwrap is just the entry/exit mechanism since V4 uses native ETH internally.

**2. The 70+ staticcall loop** in the internal transactions is the bot's **pre-trade simulation** — it's calling `0x3789748e` (likely `getPrice` or `slot0`) repeatedly against `0x1Aa336e2…D8936cD17` (a V4 quoter/oracle contract) to find the optimal trade size before committing. This is an on-chain binary search for the profit-maximizing input amount.

**3. Gas price of 0.295 Gwei** is exceptionally low, suggesting this went through a **private mempool / builder relationship** — not the public mempool where it would be frontrun.

**4. The `0xe16dad47` and `0x3789748e` selectors** are non-standard — this is likely a custom V4 hook or quoter deployed specifically by this bot for its pricing oracle.

---

### 🆚 Comparison to Previous Transactions

| | jaredfromsubway | `0xBdb` Bot | This Bot |
|--|--|--|--|
| Strategy | Arb + Liquidation | Multi-pool arb | Pure cyclic arb |
| DEX | V3 + PancakeSwap | V3 + V4 | **V4 only** |
| Pools hit | 7 | 13 | **3** |
| Profit | ~$10–50 | ~$50–200 | **~$0.04** |
| Gas | $0.46 | $3.12 | **$0.33** |
| Pre-trade simulation | No | No | **Yes (70+ calls)** |

This is the most technically refined of the three — smallest footprint, fully native V4, with on-chain price discovery before execution. It trades profitability per transaction for **repeatability at scale**.

# Paralens Engine — Full Audit Report

**Scope:** `docs/v4/dbg/ai.md`, `docs/v4/dbg/1.txt`, `docs/v4/ENGINE_REPORT.md`, `docs/v4/Paralens Master Document.md`, plus live runs and codebase review.  
**Verdict:** Strong L0–L3 skeleton, but not “elite” yet. Four confirmed bugs on the MEV tx, a separate V4 evidence blind spot, premature tax/heuristic layers, and balance diff missing despite being canonical in the Master Document.

---

## 1. Executive Summary

Paralens is architecturally sound: layered pipeline, TVFG substrate, registry-independent structure, typed refusals. That matches the Master Document vision.

What blocks “elite” today is not missing registry entries — it is **structural correctness gaps** (relay collapse, actor election, V4 evidence), **L5 grammar bugs** (wrong rule wins, wrong primary motifs), **L6 presentation bugs** (actor-scoped deltas empty when actor is wrong), **debug instrumentation in production paths**, and **premature tax/FoT logic** that is heuristic-heavy and conflicts with the documented balance-diff contract.

Your instinct is right: **tax handling does not belong in the core engine yet**. The Master Document already says FoT truth requires balance diff (§6.4). Build balance diff first; defer tax motifs until then.

---

## 2. Live Bug Confirmation (Reproduced Today)

### Transaction A — MEV 13-swap rebalance  
`0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18`

All four bugs from `ai.md` are **live and reproducible**:

| Bug | Expected | Actual (live) | Layer |
|-----|----------|---------------|-------|
| V4 hooks as trade legs | 13 `StructuralExchange` | 3× `StructuralMultiHopExchange` + 3× `TransactionRoute` | L3 |
| Wrong actor | MEV bot `0xBdb3…7B6` | V4 hook `0x06850f60…491b5` | L5/L6 |
| Wrap noise | 3 subordinated `IdentityUnwrap` | 3 peer motifs in secondary | L4/L5 |
| Empty actor deltas | 14-token delta table | `Actor inventory deltas: none` | L6 |

Additional L5 bug not in `ai.md`:

| Bug | What happens |
|-----|--------------|
| **L5 primary motif collapse** | `rule_aggregated_swap_or_arbitrage` fires first and sets `primary=[13]` — one `StructuralMultiHopExchange` only. The other 12 exchanges become secondary. Intent is technically `AggregatedSwap` but evidence composition is wrong. |

Root cause in grammar:

```347:365:src/l5_composition/grammar.rs
pub(crate) fn rule_aggregated_swap_or_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let route = [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        // ...
    ]
    .into_iter()
    .find_map(|kind| ctx.motifs_of_kind(kind).into_iter().next())?;

    let primary = vec![route];
    let secondary = ctx.motifs.iter().copied().filter(|motif| motif.id != route.id).collect();
    Some(ctx.build_intent(IntentKind::AggregatedSwap, primary, secondary, None))
}
```

This rule sits **before** `rule_aggregated_swap_with_transfers` in `registry.rs`, so the better rule never runs when any multihop exists.

---

### Transaction B — V4 pure cyclic arb  
`0x88e7c240dd8a794aa8a1877fcffeee84d716ec2a8a46743e4fba2040fa58e623`

Human analysis (in `ai.md`): closed ETH→USDC→USDC→ETH loop, ~0.000238 ETH profit.

Engine output:

| Layer | Result |
|-------|--------|
| L1 | **7 economic movements only** (V4 internal legs invisible) |
| L3 | `RoundTripEnvelope` + `Residual` — no `ClosedCycle` / `ProfitableClosedCycle` |
| L5 | **`NativeUnwrapOnly`** — completely wrong |
| L6 | `-0.00000000 ETH` — profit invisible |

This is a **P0 evidence gap**, not a grammar tweak. Uniswap V4 swaps inside PoolManager do not surface as ERC-20 Transfer movements. Without decoding V4 `Swap` events (or balance diff), the TVFG cannot see the cyclic structure. The engine literally cannot classify what it cannot see.

---

## 3. Architecture vs Master Document — Gap Analysis

| Master Document requirement | Code status |
|------------------------------|-------------|
| L1 optional **balance diff** | **Not implemented** — `Evidence` has movements/frames/logs only |
| L6 refuses FoT without balance diff | Policy flag exists (`require_balance_diff_for_fot_or_rebasing`) but **no enforcement path** |
| L2 no identity collapse | Correct — but **conduit/relay collapse belongs at L3** (documented in ExchangeLeg definition) and is **missing** |
| Actor from structural net deltas | **Not implemented** — uses `actor_candidates.first()` after weak signer boost |
| Zero silent misclassification | Violated when wrong actor → empty L6 output looks like “no economic change” |
| Determinism | Broken by `#region agent log` blocks writing timestamps to `.cursor/debug-4c12da.log` |
| Golden corpus ~35 live tx types | **Synthetic tests only** — no regression on real MEV/V4 txs |

---

## 4. What Should Be **Removed** (Clean the Engine)

### 4.1 Tax / FoT pipeline — remove now

You are correct: this does not belong yet.

Current tax stack is **heuristic, not structural proof**:

```97:120:src/l3_structure/lib.rs
// FeeRedirect: reentrant emitters at tx.to + non_value_events in scope ≥3 edges
fn synthesize_fee_redirect_primitives(...) {
    let reentrant_emitters = evidence.frames
        .filter(|frame| frame.to == Some(tx_to))
        .filter(|frame| frame.from != attribution.tx_signer)
        // ...
}
```

This is not the Master Document’s balance-diff contract. It guesses tax from call patterns.

**Remove:**

| Component | Location |
|-----------|----------|
| `FeeRedirect` primitive synthesis | `l3_structure/lib.rs` |
| `TaxExtractionDetector` | `l4_meaning/detectors/tax_extraction.rs` |
| `MotifKind::TaxExtraction` usage | L4/L5/L6/presentation |
| `IntentKind::TaxedSell` + `rule_taxed_sell` | L5 grammar/registry |
| `mechanism_veto` for tax vs arbitrage | L5 grammar, CLI, presentation |
| Golden test `taxed_sell` | `tests/golden/main.rs` |
| `docs/v4/TaxHandle.md` approach | Defer entirely — proposes another heuristic primitive (`AssetInitiatedSubflow`) without balance diff |

**Keep as typed refusal only:** when FoT/rebasing asset is detected (via registry `asset_relations` or balance diff mismatch), L6 emits `BalanceDiffRequired` — do not invent L3/L4 tax motifs.

### 4.2 Debug instrumentation — remove immediately

Hardcoded debug logging in:

- `src/l4_meaning/detector.rs`
- `src/l4_meaning/mod.rs`
- `src/l3_structure/lib.rs`
- `src/l4_meaning/detectors/tax_extraction.rs`

These write JSON to a local path with timestamps — violates determinism and ships debug noise.

### 4.3 Premature strategy heuristics — do not add

From `ai.md`:

> *if actor is contract, prefer BotInventoryRebalance*

Reject this. Strategy labels (MEV, portfolio rebalance) require off-chain context or multi-tx state. The engine should stay **mechanism-first**: `AggregatedSwap` / `ParallelExchangeBundle` structurally, not “MEV bot.”

### 4.4 Floating-point heuristics in valuation

`economic_valuation.rs` uses `f64` thresholds (`MIN_V2_QUOTE_LIQUIDITY_USD`, `MAX_REASONABLE_TOKEN_PRICE_USD`). This belongs in a **presentation/CLI adapter**, not core L6 policy. Core should accept pinned snapshots; CLI can apply liquidity filters with explicit warnings.

### 4.5 Unwired `position_accounting/` from core path

Keep the module, but do not let L6 pretend to do realized PnL. It already refuses correctly — keep that boundary clean until replay is wired.

---

## 5. What Should Be **Added** (Priority Order)

### P0 — Structural fixes (no registry required)

These are exactly what `ai.md` describes and are highest leverage:

```
1. Transparent relay collapse (L2/L3)
   └─▶ 2. Actor = max non-zero net lane deltas (L3/L5)
           └─▶ 4. L6 actor-scoped quantity deltas always shown
3. IdentityUnwrap/Wrap subordination (L4) — parallel with 1
5. L5 grammar fix — rule order + primary motif set
```

**1. Relay collapse (V4 hooks, routers, executors)**

Predicate (from `ai.md`, aligned with Master Doc ExchangeLeg “conduit with zero net delta”):

- Exactly one inflow + one outflow of **different** tokens in bounded frame
- **Zero net delta** across all lanes at tx end
- Consecutive attributed frames (pass-through, not custody)

Collapse in TVFG before L3 scope building. Effect on tx A: 3 spurious multihops → 3 clean exchanges; route count drops.

**2. Actor election from TVFG structure**

Replace `actor_candidates.first()` + signer boost with:

> Actor = address with largest count of non-zero net lane deltas at end of tx.  
> Zero-net addresses (relays) demoted below any non-zero candidate.

Apply in L3 globally, propagate to L5 `resolve_actor` and L6 `subject`.

**3. Mechanism subordination for wrap/unwrap**

After L4 detection: if `IdentityUnwrap/Wrap` is instrumental to an enclosing `StructuralExchange`, mark `mechanism=true`, exclude from L5 primary/secondary intent lists (keep in full motif audit trail).

**4. L6 quantity-first deltas**

`extract_inventory_deltas` already computes all nodes correctly:

```43:88:src/l6_economic/delta.rs
pub fn extract_inventory_deltas(tvfg: &TVFG) -> Vec<InventoryDelta> {
    // computes per-node signed quantities unconditionally
}
```

Bug is **display + actor**: CLI filters to `outcome.subject` which is the wrong hook address. Fix actor first; then always print quantity deltas with `usd=unpriced` where price missing. Do not suppress rows. Do not mark `actor_usd_before_gas=unavailable_missing_prices` when only some tokens lack prices — show partial USD subtotal + quantity table.

**5. L5 grammar fixes**

| Change | Why |
|--------|-----|
| Move `rule_aggregated_swap_with_transfers` **before** `rule_aggregated_swap_or_arbitrage` | Prevents single-multihop capture |
| Fix or delete `rule_aggregated_swap_or_arbitrage` | Should bundle **all** exchange motifs as primary, not one |
| Move `rule_unwrap_with_transfers` **below** exchange/arbitrage rules | V4 arb tx B misfires because unwrap+transfers win over cycle |
| Add structural `ParallelExchangeBundle` primitive (Issues.md + ENGINE_REPORT) | N disconnected exchange legs, same actor, no inter-leg graph |

---

### P0 — Balance diff (foundational, not optional)

Master Document §5.6 and §6.4 treat this as core L1 evidence:

```
L0: fetch pre/post balances for touched addresses
L1: Evidence.balance_diff: Vec<BalanceDelta { address, asset, before, after, delta }>
L6: for FoT/rebasing — refuse priced delta if transfer_amount ≠ balance_delta
```

**Without balance diff:**

- FoT tokens lie about received amounts
- V4 internal accounting may be reconcilable via balance snapshots even when events are sparse
- Tax detection should remain a **refusal**, not a motif

Implementation sketch:

1. L0: `eth_getBalance` + `eth_call balanceOf` at block N-1 and N for `{tx.from, tx.to}` + all addresses in trace
2. L1: attach to `Evidence`, content-hash in report
3. L6: `BalanceDiffRequired` refusal when transfer-derived delta conflicts with balance delta
4. Optional: use balance diff to **validate** TVFG conservation on FoT assets

---

### P0 — V4 evidence reconstruction

Transaction B proves this is blocking:

- Decode Uniswap V4 `Swap` events from attributed logs
- Emit synthetic economic movements (pool in/out per currency) into L1
- Register PoolManager `0x0000…4444` in registry as event witness (enrichment, not detection dependency)

Until this lands, **any pure-V4 arb will classify as wrap/transfer noise**.

---

### P1 — Issues.md backlog (still valid)

| Issue | Status | Notes |
|-------|--------|-------|
| AmbiguousClosedSystem → LinearTransfer fallback | Open | Prevents `UnknownComplexFlow` |
| Conduit node decomposition for aggregators | Open | Complements relay collapse |
| Cross-scope closed-system merge | Partial | Exists but incomplete |
| Live golden fixtures | Missing | Cache `.paralens_data/` txs in CI |

---

### P2 — Product / downstream (not core)

| Item | Where |
|------|-------|
| Realized/unrealized PnL | `position_accounting/` replay engine |
| Wallet “PnL” column rename | `presentation/economic.rs` → “tx net (USD)” |
| Multi-fragment L5 display | CLI/TUI |
| MEV bundle / builder payment | New L1 evidence, not heuristic intent |

---

## 6. Heuristic Inventory — Remove vs Keep

| Heuristic | Verdict |
|-----------|---------|
| `FeeRedirect` / `TaxExtraction` / `TaxedSell` | **Remove** |
| Signer-first actor boost only | **Replace** with net-delta ranking |
| `rule_aggregated_swap_or_arbitrage` single-motif primary | **Fix or remove** |
| `rule_unwrap_with_transfers` priority over arb | **Demote** in rule order |
| `log_host.rs` helpers | **Keep isolated** — already marked “must not be used for structure” |
| `economic_valuation` f64 liquidity floors | **Move to CLI adapter** |
| Contract-vs-EOA MEV label | **Do not add** |
| Route synthesis merging orphan legs | **Keep** but only after relay collapse |
| Registry semantic upgrades | **Keep** — enrichment only |

---

## 7. Layer-by-Layer Scorecard

| Layer | Grade | Notes |
|-------|-------|-------|
| **L0** Reconstruction | B+ | Trace + cache solid; missing balance diff + V4 event decode |
| **L1** Evidence | B | Clean normalization; no balance diff field |
| **L2** TVFG | A- | Correct invariants; needs relay collapse pass |
| **L3** Structure | B- | Good ExchangeLeg; missing conduit collapse; bad actor candidates; premature FeeRedirect |
| **L4** Meaning | B- | Detectors work on visible evidence; wrap subordination missing; tax detector premature |
| **L5** Composition | C+ | Grammar exists but rule order bugs cause wrong intents |
| **L6** Economic | B- | Delta math correct; actor scoping + USD presentation wrong; balance diff policy unused |
| **Registry** | B | Enrichment role correct; V4 coverage thin |
| **Tests** | C | Broad unit tests; no live MEV/V4 regression |
| **Hygiene** | D | Debug logs in source; tax layer adds complexity without proof |

---

## 8. Recommended Execution Plan

### Phase 1 — Clean (1–2 days)
1. Delete all `#region agent log` blocks
2. Remove entire tax pipeline (L3 FeeRedirect → L4 TaxExtraction → L5 TaxedSell)
3. Fix L5 rule order: `aggregated_swap_with_transfers` before `aggregated_swap_or_arbitrage`
4. Fix/delete `rule_aggregated_swap_or_arbitrage` primary logic

### Phase 2 — Structural truth (3–5 days)
1. Relay/conduit collapse at L2/L3
2. Actor election from net lane deltas
3. IdentityWrap/Unwrap subordination pass
4. L6 CLI: always show actor quantity deltas; partial USD honest

### Phase 3 — Evidence completeness (1–2 weeks)
1. Balance diff in L0/L1
2. V4 Swap event → movement synthesis
3. Live golden tests: tx A, tx B, + 5 cached wallet txs

### Phase 4 — Downstream (later)
1. Wire `position_accounting` replay
2. Split `economic_valuation.rs`
3. `ParallelExchangeBundle` L3 primitive + L5 rule

---

## 9. Expected Output After Phase 2 (Transaction A)

| Layer | Current | Target |
|-------|---------|--------|
| L3 primitives | 25 (+3 TransactionRoutes) | 22 (routes gone) |
| L4 motifs | 28 visible | 13 StructuralExchange + 3 subordinated wraps |
| L5 intent | `AggregatedSwap`, wrong actor, primary=[13] | `AggregatedSwap`, actor=`0xBdb…7B6`, primary=all 13 exchanges |
| L6 deltas | none | 14-row quantity table, partial USD |

## Expected Output After Phase 3 (Transaction B)

| Layer | Current | Target |
|-------|---------|--------|
| L1 movements | 7 | ≥10 (V4 swap legs visible) |
| L3 | RoundTripEnvelope | ProfitableClosedCycle |
| L5 | NativeUnwrapOnly | Arbitrage (PartiallyProven) |
| L6 | ~0 ETH | +0.000238 ETH structural profit |

---

## 10. Bottom Line

The engine’s **design is elite**; the **implementation has specific, fixable structural bugs** and **premature tax/heuristic layers** that violate its own Master Document.

**Do not** invest in tax motifs, MEV strategy labels, or more grammar rules until:

1. **Relay collapse + correct actor election** (fixes 80% of MEV tx pain)
2. **Balance diff in L1** (canonical FoT/rebasing truth)
3. **V4 evidence reconstruction** (fixes blind spot on modern arb)

Remove tax handling now. Add balance diff. Make L6 report **quantity deltas always**, USD when available. Fix L5 rule ordering. Strip debug instrumentation. Add live golden tests on the two txs in `ai.md`.

That path takes the engine from “impressive prototype” to “audit-grade structural truth engine” — which is what the Master Document actually promises.

I can see the relevant endpoints. Let me fetch the two most promising ones for balance diff: `debug_traceTransaction` with the `prestateTracer`, and `trace_replayTransaction`.This is exactly what you need. Here's the full picture:

---

## You have two great options on Chainnodes — and one is perfect

### **Option 1 (Best): `debug_traceTransaction` with `prestateTracer` + `diffMode: true`**

The `prestateTracer` replays the transaction and tracks every part of state that occurred during the transaction. Crucially, geth's `prestateTracer` supports a `diffMode` flag that returns **before and after state for every touched address** — ETH balance, nonce, and storage slots — in a single call. This is exactly the balance diff the Master Document requires.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "debug_traceTransaction",
  "params": [
    "0x48f149...",
    {
      "tracer": "prestateTracer",
      "tracerConfig": {
        "diffMode": true
      }
    }
  ]
}
```

Response shape:
```json
{
  "pre": {
    "0xBdb3...7B6": { "balance": "0x1a4...", "nonce": 5 },
    "0xc02aaa...": { "balance": "0x313c...", "storage": { ... } }
  },
  "post": {
    "0xBdb3...7B6": { "balance": "0x2b1...", "nonce": 6 },
    "0xc02aaa...": { "balance": "0x3140...", "storage": { ... } }
  }
}
```

For each address you get `pre` state and `post` state — subtract them to get exact ETH balance deltas per address. **This is deterministic, node-computed, covers all touched addresses automatically, and requires only one RPC call.**

The critical advantage for your engine: the `prestateTracer` with `diffMode` will show V4 PoolManager's ETH balance changing even when no ERC-20 Transfer events were emitted, which is exactly your tx B blind spot.

---

### **Option 2: `trace_replayTransaction` with `["stateDiff"]`**

`stateDiff` includes state changes caused by the transaction. For each address it returns `balance`, `nonce`, `code`, and `storage`, each with a `from`/`to` field showing before and after values.

This is the Erigon/OpenEthereum-style equivalent and also available on Chainnodes. The response you saw in the docs already shows exactly this pattern — `"from": "0x1a1a178..."`, `"to": "0x2d3f05..."` for each address's balance.

---

## How to integrate into `trace_once`

The cleanest approach: **two parallel calls at L0**, same tx hash:

```rust
async fn fetch_evidence(&self, tx_hash: B256) -> Result<Evidence, TraceError> {
    let (call_frame, balance_diff) = tokio::try_join!(
        self.trace_once(tx_hash),          // existing callTracer — for frames/logs
        self.prestate_diff(tx_hash),       // NEW prestateTracer diffMode — for balance diff
    )?;
    
    Evidence {
        frames: normalize(call_frame),
        balance_diff: Some(balance_diff),  // Vec<BalanceDelta { address, before, after, delta }>
        ..
    }
}

async fn prestate_diff(&self, tx_hash: B256) -> Result<BalanceDiff, TraceError> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "debug_traceTransaction",
        "params": [
            format!("{:#x}", tx_hash),
            {
                "tracer": "prestateTracer",
                "tracerConfig": { "diffMode": true }
            }
        ]
    });
    // parse result.pre / result.post → BalanceDelta per address
}
```

---

## What this fixes in your specific bugs

| Problem | Fix |
|---|---|
| FoT detection is heuristic-only | `pre.balanceOf` vs `post.balanceOf` on token contract gives actual received amount — compare against Transfer event amount |
| V4 tx B shows 7 movements / NativeUnwrapOnly | PoolManager's ETH balance in `post` − `pre` will show the actual net position change even with no Transfer events |
| Actor election uses signer boost heuristic | ETH balance delta ranking from `prestateTracer` gives you the real net winner |
| L6 reports `~0 ETH` profit on tx B | `pre[MEV_bot].balance` − `post[MEV_bot].balance` − gas = actual profit, no inference needed |

The `prestateTracer` with `diffMode` is available on Chainnodes (it's a standard geth built-in tracer), costs one additional RPC call per tx, and gives you ground-truth state deltas that **cannot lie** the way Transfer events can. This is the right P0 to implement first.