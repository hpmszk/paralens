Now I have a complete picture. Let me think through this carefully — this is an architecture problem, not a data problem.

---

## The Root Cause

The document already identifies the pattern in section 6.4:

> *"A transfer of a fee-on-transfer token where the received amount differs from the sent amount... L6 refuses priced PnL with `BalanceDiffMissingForFotOrRebasing`"*

But that only handles L6 PnL refusal. The deeper problem is **L3 has no primitive for what actually happened structurally** — so the tax flow gets absorbed into `ProfitableClosedCycle` and poisons L5 into calling it `Arbitrage`.

The fix isn't a registry. It's a new **L3 structural primitive** that is mathematically detectable from the frame tree and TVFG alone.

---

## The Structural Signature (Registry-Free)

Every tax token — regardless of implementation — produces exactly one of two structural shapes, both detectable purely from L1 call tree + L2 TVFG:

### Shape 1: `AssetInitiatedExchange`

The token contract itself calls back into a DEX **from within its own `transfer()` execution**:

```
Frame A:  User → Router           (transferFrom MEO)
Frame B:    Router → MEO Contract  (transfer)
Frame C:      MEO Contract → Router  ← KEY: asset IS the caller
Frame D:        Router → Pool        (swap MEO → ETH)
Frame E:          Pool → [dev1, dev2] (ETH out to non-sender)
```

**Predicate (pure structural):**
- Let `T` = the asset contract of the primary user flow
- There exists frame `f` where `f.caller == T`
- `f` contains a valid `ExchangeLeg` on its sub-TVFG
- `f` is a descendant of `T`'s `transfer()` call in the frame tree
- The beneficiary of `f`'s exchange `≠` `tx.origin`

This is 100% checkable from L1 frame tree + L2 sub-TVFG. No registry. No ABI. Just call depth and value flow math.

### Shape 2: `AssetBurnDuringTransfer`

The token contract sends some portion to `0x000...000` (burn sentinel) during a transfer:

- TVFG shows a `Mint/Burn` sentinel edge attached to the token asset
- The burn edge is causally nested inside a `transfer()` call
- The burn beneficiary is the zero address sentinel

Already representable via existing TVFG mint/burn sentinels at L2 — just needs a dedicated L3 primitive.

---

## The Fix: One New L3 Primitive

Add `AssetInitiatedSubflow` to the closed set of L3 structural primitives alongside `ExchangeLeg`, `MultiHopRoute`, `ClosedCycle`, `ProfitableClosedCycle`, `RoundTripEnvelope`:

```
AssetInitiatedSubflow {
    asset: Address,           // the token contract that became an agent
    subflow_kind: ExchangeLeg | LinearTransfer,
    frame_evidence: FrameIndex,  // the re-entrant frame where asset == caller
    beneficiaries: Vec<Address>, // where the extracted value went
    extracted_value: TokenDelta, // how much was diverted
    extraction_ratio: Rational,  // extracted / primary_flow_amount
}
```

**Why L3 and not L4?** Because this is a mathematical fact about the call tree and value flow — the same reason `ProfitableClosedCycle` lives at L3. It requires zero semantic knowledge. An asset initiating a subflow from within its own transfer is structurally anomalous regardless of what that asset is.

---

## Cascading Fix Through L4 and L5

### New L4 Motif: `EmbeddedAssetFee`

```
MotifKind::EmbeddedAssetFee {
    asset: Address,
    fee_amount: TokenDelta,
    fee_recipients: Vec<Address>,
    fee_ratio: Rational,
    status: StructurallyClosed,  // no registry needed
}
```

This replaces the current situation where the tax sub-flow gets absorbed into `ClosedValueFlow` or `CyclicArbitrage` with no semantic distinction.

### Updated L5 Grammar

Add two new composition rules **before** the `Arbitrage` rule:

```
// Rule priority N (before Arbitrage):
if primary == StructuralExchange | LinearTransfer
   && secondary contains EmbeddedAssetFee
→ intent = TaxedSell {
      primary_flow: ...,
      fee_motif: ...,
      net_received: primary - fee,
  }
  status = StructurallyClosed
  confidence = High

// Rule priority N+1:
if primary == ProfitableClosedCycle
   && ALL profit_sources have AssetInitiatedSubflow origin
→ REJECT Arbitrage classification
   intent = TaxedSell
```

The second rule is the direct fix for the current misclassification: a `ProfitableClosedCycle` where **the profit source is the asset's own re-entrant swap** is not arbitrage — the "cycle" only exists because the tax contract manufactures it.

---

## Why This Is Correct for All Tax Token Variants

| Tax Type | Structural Signal | Detected By |
|---|---|---|
| Dev wallet sell tax (MEO) | Asset re-enters DEX, ETH → non-sender | `AssetInitiatedSubflow` Shape 1 |
| Burn tax (Safemoon) | Tokens → `0x000` during transfer | `AssetInitiatedSubflow` Shape 2 |
| LP acquisition tax | Asset buys LP from its own transfer | `AssetInitiatedSubflow` Shape 1 |
| Buy tax | Same shapes, triggered on buy not sell | Same primitives, different flow direction |
| Multi-recipient tax (id=1, id=2) | Multiple beneficiaries in subflow | `beneficiaries: Vec<Address>` captures both |
| Novel tax variant | Any new variant still requires either re-entrant DEX call or burn-to-zero | One of two shapes |

The reflection/redistribution mechanism (balances updated without explicit Transfer events) remains a known `BalanceDiffMissingForFotOrRebasing` refusal — that's a provider evidence gap, not a structural detection problem, and it's already correctly handled.

---

## What Changes in the Codebase

| Layer | Change |
|---|---|
| L3 | Add `AssetInitiatedSubflow` primitive detector. Input: frame tree from L1 + sub-TVFG from L2. Predicate: `f.caller == asset_of_primary_flow && f.is_descendant_of(transfer_frame) && beneficiary != tx_origin` |
| L4 | Add `EmbeddedAssetFee` motif detector consuming `AssetInitiatedSubflow`. Status always `StructurallyClosed`. |
| L5 | Add `TaxedSell` / `TaxedSwap` intent kinds to the grammar. Insert rule **before** `Arbitrage` that matches `StructuralExchange + EmbeddedAssetFee`. Add guard rule blocking `Arbitrage` classification when all profit sources are `AssetInitiatedSubflow`. |
| L6 | Upgrade: when `EmbeddedAssetFee` is present, token-delta PnL for the user can be computed exactly as `primary_delta - fee_delta` without balance diff, because the fee is structurally attributed. |
| Golden corpus | Add MEO-type fixture, burn-tax fixture, multi-recipient fixture. All must produce `TaxedSell` with `StructurallyClosed` status. |

The existing `BalanceDiffMissingForFotOrRebasing` refusal in L6 remains valid for the reflection case. Everything else is now classifiable without registry.

## Transaction Analysis: HULEZHI Auto-Liquidity Tax Token

This is a **different tax token variant** from MEO — and importantly, one that exposes a gap in the `AssetInitiatedSubflow` framework proposed earlier.

---

### What This Transaction Actually Is

**vitalik sells 10,000,000 HULEZHI.** But the token has an **auto-liquidity tax** — not a dev wallet tax.

**Phase 1 — Tax Extraction + Auto-Liquidity (token contract initiated):**

| Step | What Happened |
|---|---|
| vitalik → token contract | 300,000 HULEZHI (3% tax skimmed on transfer) |
| Token contract → Pool | 1,605.93 HULEZHI → swap → 0.000156601 WETH |
| WETH → 0x230353Ce → token contract | WETH returned to token contract |
| Token contract → Router.addLiquidity | 1,605.93 HULEZHI + 0.000157021 WETH |
| LP tokens minted → `0x000...dEaD` | **LP permanently burned** |

**Phase 2 — vitalik's actual sell:**

| Step | What Happened |
|---|---|
| vitalik → Pool | 9,700,000 HULEZHI directly |
| Pool → Router → vitalik | 0.319256 ETH (~$597) |

The tax mechanism adds liquidity then **burns the LP tokens to the dead address** — deepening the pool permanently. No dev wallets. No ETH extraction. Pure auto-liquidity.

---

### What ParaLens Got Right vs. Wrong

| | Status |
|---|---|
| **Actor = vitalik.eth** | ✅ Correct (unlike MEO where it attributed to the pool) |
| **IdentityUnwrap Proven** | ✅ Correct |
| **LiquidityAdd Candidate** | ⚠️ Detected but orphaned — not linked to the tax mechanism |
| **CyclicArbitrage as primary** | ❌ Wrong — the cycle IS the auto-liquidity mechanism |
| **Arbitrage intent** | ❌ Wrong — should be TaxedSell |
| **LP burn to dead address** | ❌ Not captured anywhere |

The `LiquidityAdd Candidate` is the key signal that distinguishes this from MEO — the system saw it, but the L5 grammar didn't know how to compose it with the `CyclicArbitrage` to produce the right intent.

---

### Why This Breaks the Earlier `AssetInitiatedSubflow` Proposal

The MEO shape was:

```
Asset contract → swap → ETH → external wallets (non-sender beneficiaries)
```

The HULEZHI shape is:

```
Asset contract → swap → ETH → back to asset contract → addLiquidity → LP → dead address
```

The critical difference: **there is no leaked ETH to external wallets**. The WETH returns to the asset contract. So the beneficiary ≠ sender check doesn't fire — the cycle is closed. The `ProfitableClosedCycle` L3 primitive fires correctly in structure, but the profit endpoint is not a real beneficiary — it's immediately re-committed to the pool and burned.

This means we need a **third shape** for `AssetInitiatedSubflow`:

---

### The Complete Tax Primitive Taxonomy (All Three Shapes)

**Shape 1: `AssetInitiatedDevExtraction`** (MEO)
```
Predicate:
  f.caller == asset_contract
  f contains ExchangeLeg
  f is descendant of transfer() frame
  beneficiaries(f) ∩ {tx.origin, dead_sentinel, zero_sentinel} == ∅
```

**Shape 2: `AssetInitiatedBurn`** (Safemoon-style)
```
Predicate:
  During transfer(), asset_contract emits transfer to zero_sentinel
  burn_amount < transfer_amount
  No exchange subflow
```

**Shape 3: `AssetInitiatedAutoLiquidity`** (HULEZHI) — **new**
```
Predicate:
  f1.caller == asset_contract, f1 contains ExchangeLeg (swap)
  f2.caller == asset_contract, f2 contains LiquidityAdd (addLiq)
  f1 and f2 are both descendants of transfer() frame
  LP tokens from f2 are minted to dead_sentinel (0x000...dEaD)
  WETH from f1 feeds into f2 (f1 output ≈ f2 WETH input)
```

The dead sentinel check is the key predicate — `0x000...dEaD` is structurally distinguishable from a real beneficiary address and already tracked as a burn sentinel in L2.

---

### Updated L4 Motif

```
MotifKind::AutoLiquidityTax {
    asset: Address,
    swap_amount: TokenDelta,         // tokens sold for ETH
    lp_burned: TokenDelta,           // LP tokens sent to dead
    lp_pool: Address,                // which pool got deeper
    status: StructurallyClosed,
}
```

This **also upgrades the orphaned `LiquidityAdd Candidate`** — instead of being a dangling motif with no parent, it becomes evidence consumed by `AutoLiquidityTax`, raising its confidence from `Candidate` to `StructurallyClosed`.

---

### Updated L5 Grammar

```
// Before Arbitrage rule:

if primary == StructuralExchange | LinearTransfer
   && secondary contains AssetInitiatedDevExtraction
→ TaxedSell { mechanism: DevWallet }   // MEO case

if primary == StructuralExchange | LinearTransfer  
   && secondary contains AutoLiquidityTax
→ TaxedSell { mechanism: AutoLiquidity }   // HULEZHI case

if primary == StructuralExchange | LinearTransfer
   && secondary contains AssetInitiatedBurn
→ TaxedSell { mechanism: Burn }

// Guard: veto Arbitrage when cycle source is AssetInitiatedSubflow
if primary == ProfitableClosedCycle
   && cycle_initiator == asset_of_primary_flow
→ REFUSE Arbitrage, emit TaxedSell with AssetInitiatedMechanism
```

---

### Summary of All Three Cases Against ParaLens Output

| Transaction | Tax Shape | ParaLens L5 | Correct L5 |
|---|---|---|---|
| MEO | DevExtraction | Arbitrage / actor=pool ❌ | TaxedSell{DevWallet} / actor=vitalik |
| HULEZHI | AutoLiquidity | Arbitrage / actor=vitalik ⚠️ | TaxedSell{AutoLiquidity} / actor=vitalik |
| Safemoon-type | Burn | (not tested yet) | TaxedSell{Burn} |

Actor attribution improved between MEO and HULEZHI — that's a real signal the pipeline is maturing. The remaining misclassification is purely at L3→L5 composition: `ProfitableClosedCycle` needs to be vetoed as the primary motif whenever its initiator is the asset contract itself.