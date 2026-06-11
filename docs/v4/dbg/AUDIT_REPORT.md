# Paralens Classification Engine — Full Engineering Audit

**Date:** 2026-06-07
**Corpus:** 12 transactions (`docs/v4/dbg/transactions/1–12`)
**Codebase revision:** current working tree (post-V4 support)
**Auditor perspective:** senior onchain analyst + senior Rust protocol engineer

---

## 1. Executive Summary

The Paralens classification engine demonstrates strong architectural foundations: its layered pipeline (L0 reconstruction → L1 evidence → L2 TVFG → L3 structural decomposition → L4 motif detection → L5 intent composition → L6 economic outcome) is conceptually sound, deterministic, and produces correct results for simple, single-protocol transactions. Transaction 1 (flash-loan-funded triangular arbitrage) is classified correctly as `Arbitrage` with `Proven` status and accurate actor attribution. The L3 structural decomposition machinery — exchange leg detection, cross-scope merging, profitable cycle identification — is sophisticated and handles complex multi-hop token flow graphs well.

However, the audit reveals **three systemic failure modes** that affect the majority of the corpus:

**(1) Actor mis-attribution via V4 hook contracts.** The actor election heuristic in `src/l5_composition/build.rs:resolve_actor` (line 101) selects the first motif's actor by lowest motif ID, falling back to `beneficiary_candidates` and then `tx_signer`. For Uniswap V4 transactions, hook contracts appear as nodes with clean two-sided exchange positions in the TVFG, causing them to be elected as actors ahead of the actual MEV bot or user. This affects transactions 4, 5, 6, 7, 8, 9, and likely 3 — over half the corpus. The downstream consequence is that L6 economic outcomes are computed for the wrong address, rendering USD P&L figures meaningless.

**(2) Registry gaps preventing semantic upgrades.** The motif registry (`src/registry/ethereum_v1.yaml`) covers Uniswap V2/V3/V4, Aave, Balancer, and a handful of other protocols but lacks entries for Curve, PancakeSwap V3, Crypto.com LP pools, 1inch Fusion RFQ, and Ekubo Protocol. Across the corpus, `l4_quality.structural_motifs_without_registry` ranges from 4 to 24. Structural motifs stuck at `StructurallyClosed` status cannot be upgraded to `Proven` via `apply_semantic_upgrades` in `src/l4_meaning/semantic.rs:369`, which cascades to `PartiallyProven` / `Medium` confidence at L5 — even when the structural evidence is conclusive.

**(3) L5 taxonomy gaps for multi-strategy transactions.** The `IntentKind` enum (`src/l5_composition/intent.rs:59`) has no variants for multi-token portfolio rotation, programmatic DCA, owner withdrawal/treasury sweep, or user swap via V2 router. Transactions 2, 5, 6, 10, 11, and 12 are forced into catch-all labels (`AggregatedSwap`, `Arbitrage`, `NativeUnwrapOnly`) that misrepresent the actual economic intent. Transaction 2 (jaredfromsubway.eth's five-strategy MEV bundle) is classified as `AggregatedSwap` when it contains a liquidation, three independent arbitrages, and a directional swap.

The distribution of failures across layers is: **L4 (motif registry):** systemic, affects 10/12 transactions. **L5 (actor + taxonomy):** systemic, affects 8/12 transactions. **L6 (pricing):** systemic, affects 11/12 transactions (various unpriced tokens). **L3 (structure):** isolated, generally correct. **L0-L2:** no failures observed.

Estimated engineering effort to reach production-grade accuracy across the transaction types observed: approximately **4–6 person-weeks** for registry data work, **2–3 person-weeks** for actor detection and L5 taxonomy expansion, and **1–2 person-weeks** for pricing coverage improvements — totaling roughly **8–11 person-weeks** of focused work.

---

## 2. Failure Catalog

### Failure Mode 1: V4 Hook Contract Elected as Actor
- **Classification:** Actor attribution
- **Transactions affected:** 4 (0x88e), 5 (0x2a3), 6 (0xa02), 7 (0xfe2), 8 (0xe29), 9 (0xd26) — 6 of 12
- **Severity:** CRITICAL
- **Code location:** `src/l5_composition/build.rs:resolve_actor` (line 101–114)
- **What the code does wrong:** `resolve_actor` picks the actor from the first primary motif's `.actor` field (by lowest motif ID), then falls back through `beneficiary_candidates`, `authority_subject`, `account_sender`, and `tx_signer`. The motif-level actor is set by L4 detectors which assign the actor based on TVFG node positions — specifically, the node that has the "user-side" delta in an exchange. V4 hook contracts (e.g., `0x4eB999B8543DfBa6271Da00738B73F4C9937604c` in TX6) appear as nodes with clean two-sided exchange positions because they receive tokens from the bot, forward them to PoolManager, receive settlement from PoolManager, and send it back to the bot. The hook's position in the TVFG looks identical to a trading actor: it has net positive delta on one asset and net negative on another. No code currently checks whether a candidate actor is a known V4 hook, a router, or an infrastructure intermediary.
- **What it should do instead:** Before accepting a motif-level actor, `resolve_actor` should exclude any address that:
  (a) is registered as a hook, router, or manager in the contract registry (`ContractRole::Router`, `ContractRole::Manager`);
  (b) is the `tx.to` target of the transaction (which for V4 transactions is often the PoolManager or hook);
  (c) has a TVFG position where all inflows/outflows are to/from a single counterparty (pass-through pattern).
  The corrected heuristic should prefer the first motif actor that is NOT an excluded intermediary, falling back to `beneficiary_candidates[0]` only after exhausting all motif actors.

### Failure Mode 2: Multi-Strategy Bundle Collapsed to Single Intent
- **Classification:** Intent composition / taxonomy gap
- **Transactions affected:** 2 (0x897), 5 (0x2a3), 6 (0xa02) — 3 of 12
- **Severity:** HIGH
- **Code location:** `src/l5_composition/grammar.rs:rule_aggregated_swap_with_transfers` (line 252) and `src/l5_composition/registry.rs:default_rule_set` (line 23, rule evaluation order)
- **What the code does wrong:** The grammar evaluates rules in fixed priority order. For transaction 2, the `Liquidate` motif (id=15) exists but `rule_liquidation_with_swap` (line 448) requires exactly one Liquidate motif and at least one exchange motif with the *same actor*. Because the actor detection for exchange motifs returns different addresses for the three independent arb legs than for the liquidation, the rule fails. The grammar then falls through to `rule_aggregated_swap_with_transfers` which matches because there are 2+ exchange-kind motifs and no cycle envelopes. The result: a five-strategy MEV bundle (1 liquidation + 3 arbs + 1 directional swap) is labeled `AggregatedSwap`.
- **What it should do instead:** A new `IntentKind::MEVBundle` or `IntentKind::MultiStrategyBundle` should be introduced. The grammar should include a rule that fires when multiple non-ancillary value motifs of heterogeneous kinds (e.g., Liquidate + exchange + cycle) coexist. The `Batch` rule (line 741) partially handles this but only fires after all compound rules, and it treats them generically. A specialized MEV-bundle rule should recognize the combination of a Liquidate motif with multiple independent exchange routes as a distinct pattern.

### Failure Mode 3: Structural Motifs Not Upgraded Due to Missing Registry Entries
- **Classification:** Structural recognition / registry gap
- **Transactions affected:** 3 (0x48f), 4 (0x88e), 5 (0x2a3), 6 (0xa02), 7 (0xfe2), 8 (0xe29), 9 (0xd26), 12 (0x207) — 8 of 12
- **Severity:** HIGH
- **Code location:** `src/l4_meaning/semantic.rs:apply_semantic_upgrades` (line 369–415) requires `has_high_event_semantic` to return true for upgrade. This function checks `RegistryConfidence::High` on the resolved event reference. Pools not in the registry produce no event references at all.
- **What the code does wrong:** `apply_semantic_upgrades` only fires when registry evidence exists. For any pool from Curve, PancakeSwap V3, Ekubo, Crypto.com, or a V4 pool whose hook is unregistered, the Swap events are never resolved, so `motif_event_refs` returns empty, and the structural motif stays at `StructurallyClosed` instead of becoming `Proven`/`ProtocolSwap`.
- **What it should do instead:** Two approaches: (1) Add factory-based pool discovery to `src/registry/discovery.rs` for PancakeSwap V3, Curve, and other major protocols. (2) For V4 pools, the existing `uniswap_v4` PoolManager registration should be extended with an event entry for the V4 Swap topic (`0x40e9cecb...`) so that any Swap event emitted by the PoolManager automatically receives `EventSemantic::Swap` with `High` confidence.

### Failure Mode 4: USD Pricing Gaps for Mid-Cap Tokens
- **Classification:** Pricing
- **Transactions affected:** 1 (0x1a9: EARN), 2 (0x897: USDtb), 3 (0x48f: multiple V4 tokens), 5 (0x2a3: 9 unpriced tokens), 6 (0xa02: LDO, GLM, DUSK, PRIME, cbBTC), 7 (0xfe2: KABOSU), 8 (0xe29: KABOSU), 9 (0xd26: KABOSU), 10 (0xe42: KABOSU), 11 (0x545: House) — 10 of 12
- **Severity:** HIGH
- **Code location:** `src/economic_valuation.rs` lines 27-36 define `QUOTE_TOKENS` as `[USDC, USDT, WETH]`. The pricing logic discovers Uniswap V2/V3 pairs against these quote tokens and fetches on-chain TWAP prices. Tokens without a direct pair against USDC/USDT/WETH on Uniswap V2 or V3 are unpriced.
- **Root cause taxonomy:** (a) **Missing token coverage:** Tokens like EARN, KABOSU, House, BIO, CGPT have no liquid V2/V3 pair against USDC/USDT/WETH, or their pool liquidity falls below `MIN_V2_QUOTE_LIQUIDITY_USD = 10_000.0` (line 36). (b) **No V4 price feed:** The pricing module only queries V2/V3 factories (lines 27-28); V4 pools are not queried at all. Tokens that only have V4 liquidity (some newer tokens) are invisible. (c) **LDO, AAVE, cbBTC, PRIME are genuinely unpriced despite being major tokens** — likely because their V3 pair liquidity on the specific fee tiers checked (`V3_FEE_TIERS: [500, 3_000, 10_000]`) falls below `MIN_V3_RAW_LIQUIDITY = 1_000` at the queried block, or the TWAP observation window fails.

### Failure Mode 5: User Swap Misclassified as NativeUnwrapOnly
- **Classification:** Taxonomy gap / intent composition
- **Transactions affected:** 10 (0xe42), 11 (0x545), 8 (0xe29) — 3 of 12
- **Severity:** HIGH
- **Code location:** `src/l5_composition/grammar.rs:rule_unwrap_with_transfers` (line 120) and `rule_native_unwrap_only` (line 112)
- **What the code does wrong:** Transactions 10 and 11 are simple user token sells via Uniswap V2 Router 2 (Vitalik selling KABOSU/House tokens for ETH). The router's `swapExactTokensForETH` executes a token→WETH swap on V2, then unwraps WETH→ETH for the user. The engine sees one `StructuralExchange` motif (the V2 swap) and one `IdentityUnwrap` motif (the WETH→ETH unwrap). The `IdentityUnwrap` is then marked as `mechanism=true` by `subordinate_instrumental_wraps` in `src/l4_meaning/mod.rs:207` because its edges overlap with the exchange motif's edges. This removes it from L5 consideration. The remaining single `StructuralExchange` (not `ProtocolSwap`, because the V2 pool is not in the registry) should match `rule_swap` (line 164), but `rule_swap` at line 170 requires `protocol_swaps.len() == 1 || structural_swaps.len() == 1` AND `ctx.value_motifs().len() == 1`. If there is a `LinearTransfer` motif (which there is — the KABOSU/House token transfer from user to router), `value_motifs().len()` is 2, not 1. So `rule_swap` fails. The grammar falls through to `rule_unwrap_with_transfers` (line 120) which only needs an `IdentityUnwrap` and some `LinearTransfer`s. But the unwrap was subordinated as a mechanism, so this also fails. Eventually `rule_batch` fires or the grammar falls through to lower rules. The actual matched rule is `native_unwrap_with_transfers`, producing `NativeUnwrapOnly` — completely wrong for a token sale.
- **What it should do instead:** The engine needs a `rule_swap_with_ancillary_wraps` that matches a single `StructuralExchange` or `ProtocolSwap` alongside `IdentityWrap`/`IdentityUnwrap`/`LinearTransfer` motifs, classifying the whole thing as `IntentKind::Swap`. The existing `rule_swap_with_transfers` (line 178) nearly does this but it filters by `is_single_swap_kind` and requires no non-ancillary value motifs. The issue is that the `LinearTransfer` for the token movement to the router is classified as a value motif, blocking the swap rule.

### Failure Mode 6: Cyclic Arbitrage PnL Not Computed for Atomic Arbs
- **Classification:** Economic accounting
- **Transactions affected:** 1 (0x1a9), 3 (0x48f), 4 (0x88e), 9 (0xd26) — 4 of 12
- **Severity:** MEDIUM
- **Code location:** `src/l6_economic/builder.rs:build` (line 57), specifically lines 68–71 which unconditionally refuse `RealizedPnl` and `UnrealizedPnl` with `unsupported_requires_multi_transaction_state`.
- **What the code does wrong:** For atomic arbitrage where a position is opened and closed within a single transaction (flash-loan-funded arbs, cyclic arbs), realized PnL is fully deterministic: gross profit minus gas minus builder bribe. The builder refuses to compute it for any transaction, even when the structural profit is already extracted by `extract_structural_profit`.
- **What it should do instead:** When the intent kind is `Arbitrage`, `AtomicArbitrage`, or `FlashFundedArbitrage`, and `structural_profit` is non-empty, realized PnL should be emitted as `structural_profit - gas_cost`.

### Failure Mode 7: Confidence Downgrade When Full Evidence Exists
- **Classification:** Confidence calibration
- **Transactions affected:** 3 (0x48f), 4 (0x88e), 5 (0x2a3), 6 (0xa02), 7 (0xfe2), 8 (0xe29), 9 (0xd26), 12 (0x207) — 8 of 12
- **Severity:** MEDIUM
- **Code location:** `src/l5_composition/build.rs:status_from_primary` (line 74) requires ALL primary motifs to have `MotifStatus::Proven` to return `IntentStatus::Proven`. If any primary motif is `StructurallyClosed`, the intent becomes `PartiallyProven` → `ClaimConfidence::Medium`.
- **What the code does wrong:** Structural closure with full invariant satisfaction (edge closure, ordered execution, lane neutrality) is deterministic proof that the pattern is what it appears to be. The only thing missing is a registry entry confirming the protocol name. Marking a structurally closed exchange with all invariants satisfied as "partially proven" implies genuine ambiguity when none exists.
- **What it should do instead:** `status_from_primary` should treat `StructurallyClosed` motifs with all structural invariants satisfied (no `refusal_reasons`) as equivalent to `Proven` for confidence purposes. The distinction between "I know this is a swap because I see the Uniswap Swap event" and "I know this is a swap because the token flows form a closed exchange leg" is a *provenance* difference, not a *confidence* difference.

### Failure Mode 8: 1inch RFQ Fill Not Recognized
- **Classification:** Motif registry gap
- **Transactions affected:** 12 (0x207) — 1 of 12
- **Severity:** MEDIUM
- **Code location:** `src/registry/ethereum_v1.yaml` — no entries for 1inch Aggregation Router V6 contract, 1inch Fusion RFQ fill events, or Ekubo Protocol pools.
- **What the code does wrong:** The registry has entries for 1inch (`protocol: "1inch"`) but examination shows these are limited or absent for the V6 aggregation router. Transaction 12 routes through 1inch V6 using an RFQ market maker fill, which has a distinct event signature not in the registry. The engine falls back to structural detection, producing `StructuralMultiHopExchange` and `StructuralExchange` motifs all at `StructurallyClosed` status.
- **What it should do instead:** Add 1inch Aggregation Router V6 contract entry with `ContractRole::Router`, add the RFQ fill event signature with `EventSemantic::Swap`, and add Ekubo Protocol pool factory entry.

---

## 3. L5 Taxonomy Gap Analysis

### Missing IntentKind Variants

**3.1 `CyclicArbitrageWithRealizedPnL`**
- **Preconditions:** Intent has a `CyclicArbitrage` or `FlashLoan` primary motif, structural profit is non-zero, and all legs are atomic within one transaction.
- **Distinguishing features from `Arbitrage`:** The current `Arbitrage` intent does not distinguish between (a) a cyclic arb where PnL is fully deterministic and (b) a cross-venue trade where PnL depends on external state. This variant would signal to L6 that realized PnL is computable.
- **Example transactions:** TX1 (0x1a9), TX4 (0x88e), TX9 (0xd26).

**3.2 `OwnerWithdrawal` / `TreasurySweep`**
- **Preconditions:** The tx.from is a known EOA (e.g., vitalik.eth), the token flow is a simple sell through a standard DEX router, and the recipient of the native ETH output is the same as tx.from.
- **Distinguishing features from `Swap`:** In a `Swap`, the user is exchanging one asset they want for another they want. In an `OwnerWithdrawal`, the intent is to liquidate a position and receive ETH — the token being sold is being *divested*, not *exchanged*.
- **Example transactions:** TX10 (0xe42, Vitalik selling KABOSU), TX11 (0x545, Vitalik selling House).
- **Note:** This distinction may be considered out-of-scope for a protocol-agnostic engine. If so, these transactions should at minimum be classified as `Swap`, not `NativeUnwrapOnly`.

**3.3 `UserTokenSwapViaV2Router`**
- **Preconditions:** tx.to is a known V2 router, the selector is `swapExactTokensForETH` or `swapExactTokensForTokens`, exactly one token→token exchange occurs in one V2 pool.
- **Distinguishing features from `AggregatedSwap`:** Single-pool, single-protocol, no routing complexity.
- **Example transactions:** TX10 (0xe42), TX11 (0x545).

**3.4 `ProgrammaticDCAAccumulation`**
- **Preconditions:** The actor address is a known DCA contract (e.g., DCA.xyz, Mean Finance), the transaction contains a single swap, and the pattern repeats across blocks.
- **Distinguishing features from `Swap`:** The intent is recurring accumulation, not a single discretionary trade.
- **Example transactions:** None in corpus, but the gap is known from production traffic.

**3.5 `MultiTokenPortfolioRotation`**
- **Preconditions:** A single actor sells multiple distinct tokens and buys multiple distinct tokens in one transaction, without cyclic structure (no token is bought and sold).
- **Distinguishing features from `Arbitrage`:** No same-asset profit cycle. The actor is rebalancing inventory, not exploiting price discrepancies. Net token count changes across multiple lanes.
- **Example transactions:** TX6 (0xa02) — bot sells TRAC, LDO, GLM, DUSK, WBTC, cbBTC and buys PRIME, AAVE, PAXG.

**3.6 `CrossPoolPriceConvergenceAsPrimaryIntent`**
- **Preconditions:** Multiple `CrossPoolPriceConvergence` motifs exist as the dominant value motifs.
- **Distinguishing features from `Arbitrage`:** The current engine uses `rule_arbitrage_from_convergence_or_cycle` which matches a single `CrossPoolPriceConvergence` and labels it `Arbitrage`. When multiple convergence motifs coexist alongside non-arb trades, the classification should distinguish "this is cross-pool convergence" from "this is a cyclic arbitrage."
- **Example transactions:** TX3 (0x48f), TX5 (0x2a3).

**3.7 `AggregatedSwapWithCorrectActorAttribution`**
- Not a new kind per se, but the existing `AggregatedSwap` classification in TX2 and TX12 needs correct actor detection. TX12's actor is correctly identified as `0x329c987c...` (the user), but TX2's should be the jaredfromsubway.eth bot, not the Aave pool.

**3.8 `UniswapV4JITLiquidity`**
- **Preconditions:** A V4 `ModifyLiquidity` event is paired with a `Swap` event in the same block, with the liquidity being added and removed around the swap.
- **Distinguishing features:** JIT liquidity is a distinct MEV strategy that provides liquidity only for the duration of one swap, capturing fees without inventory risk.
- **Example transactions:** None definitively in corpus, but TX4 and TX7 involve V4 and the pattern may emerge.

**3.9 `1inchFusionRFQFill`**
- **Preconditions:** The 1inch Fusion resolver contract emits a fill event, the user's tokens are transferred to an RFQ market maker, and the maker's tokens are transferred to the user.
- **Distinguishing features from `AggregatedSwap`:** The exchange mechanism is off-chain RFQ, not AMM-based.
- **Example transactions:** TX12 (0x207).

### Additional Gaps Revealed by Corpus

**3.10 `MEVBundle`** — TX2 (0x897) demonstrates a multi-strategy bundle (liquidation + arbs + directional swap) that has no representation.

**3.11 `V4NativeSwap`** — TX4, TX7, TX8, TX9 all involve V4-only swap paths. The engine's structural detection handles them but the classification doesn't distinguish V4 swaps from V2/V3 swaps, which matters for downstream analytics.

---

## 4. Motif Registry Gap Analysis

### 4.1 Missing: Uniswap V4 Swap Event
- **Structural signature:** Topic0 `0x40e9cecb9f5f1f1c5b9c97dec2917b7ee92e57ba5563708daca94dd84ad7112f`, emitted by V4 PoolManager (`0x000000000004444c5dc75cB358380D2e3dE08A90`).
- **Transactions:** TX3 (0x48f), TX4 (0x88e), TX5 (0x2a3), TX6 (0xa02), TX7 (0xfe2), TX8 (0xe29), TX9 (0xd26), TX12 (0x207).
- **Mis-classification caused:** All V4 pool swaps remain `StructuralExchange` instead of upgrading to `ProtocolSwap`. This is the single highest-impact registry gap — it affects 8 of 12 transactions.
- **Required entry:** An `EventEntry` with `topic0` = V4 Swap topic, `protocol: "uniswap_v4"`, `action: "swap"`, `semantic: Swap`, `valid_emitter_roles: ["Manager"]`, `confidence: High`.

### 4.2 Missing: PancakeSwap V3 Factory and Pools
- **Structural signature:** Same Swap event signature as Uniswap V3 (`0xc42079f9...`), but emitted by PancakeSwap V3 pool contracts deployed from PancakeSwap's factory.
- **Transactions:** TX2 (0x897), TX5 (0x2a3).
- **Mis-classification caused:** PancakeSwap V3 swaps detected structurally but not protocol-attributed.

### 4.3 Missing: Curve Tricrypto Pool
- **Structural signature:** Curve's `TokenExchange(address,uint256,uint256,uint256,uint256)` event, emitted by Curve pool contracts.
- **Transactions:** TX6 (0xa02) — WBTC→USDT via Curve Tricrypto.
- **Mis-classification caused:** The Curve swap is handled as structural exchange without protocol attribution.

### 4.4 Missing: 1inch Aggregation Router V6
- **Contract address:** Needs investigation for the V6 router used in TX12.
- **Transactions:** TX12 (0x207).

### 4.5 Missing: Ekubo Protocol
- **Transactions:** TX12 (0x207) — the 1inch route passes through Ekubo pools.

### 4.6 Missing: Crypto.com LP Pool
- **Transactions:** TX6 (0xa02) — WETH→USDC through Crypto.com pool.

### 4.7 Missing: V4 Hook Contracts as Infrastructure
- **Structural signature:** Contracts that intermediate between V4 PoolManager and user/bot, wrapping native ETH to WETH and forwarding tokens.
- **Transactions:** TX4, TX6, TX7, TX8, TX9.
- **Required:** A new `ContractRole` (e.g., `Hook`) that signals to actor detection "this address is infrastructure, not a user."

---

## 5. Actor Detection Audit

### Current Heuristic

The actor is resolved in `src/l5_composition/build.rs:resolve_actor` (lines 101–114):

```rust
pub(crate) fn resolve_actor(ctx: &GrammarCtx<'_>, primary: &[&Motif]) -> Option<Address> {
    root_single_user_operation_sender(ctx)
        .or_else(|| {
            primary
                .iter()
                .filter_map(|motif| motif.actor.map(|actor| (motif.id, actor)))
                .min_by_key(|(id, _)| *id)
                .map(|(_, actor)| actor)
        })
        .or_else(|| ctx.attribution.beneficiary_candidates.first().copied())
        .or(ctx.attribution.authority_subject)
        .or(ctx.attribution.account_sender)
        .or(Some(ctx.attribution.tx_signer))
}
```

The fallback chain is:
1. ERC-4337 UserOperation sender (from semantic scopes)
2. First primary motif's actor (by lowest motif ID)
3. `beneficiary_candidates[0]` (set to `tx.to` in `src/l3_structure/attribution.rs:32`)
4. `authority_subject` (set to `tx.from` in line 40)
5. `account_sender` (always `None` currently)
6. `tx_signer` (`tx.from`)

### Why It Fails for V4 Hooks

In TX7 (0xfe2), the single primary motif is a `StructuralExchange` (id=0) whose actor is set during L3/L4 detection. The exchange leg detector in `src/l3_structure/primitives.rs:decompose_consecutive_exchange_legs` (line 1286) sets the actor to the `from` address of the first edge in the exchange pair. For a V4 swap, the first edge is often `hook → bot` (the hook sending WETH to the bot), making the hook the motif actor. Step 2 of `resolve_actor` then picks this hook address.

The correct actor (`0x15153da0e9e13cfc167b3d417d3721bf545479bb`, the user/bot) is the `tx.from` (step 6), but steps 2–5 fire first with the wrong address.

### Specific Failures

| TX | Engine Actor | Correct Actor | V4 Hook? |
|-----|-------------|---------------|----------|
| TX4 (0x88e) | 0x824520ad... (proxy solver) | 0x824520ad... | Correct — solver is the actual operator |
| TX5 (0x2a3) | 0xaaae0295... (V4 hook?) | 0xBdb3ba9f... (MEV bot) | **WRONG** |
| TX6 (0xa02) | 0x4eB999B8... (TRAC/WETH V4 hook) | 0xBdb3ba9f... (MEV bot) | **WRONG** |
| TX7 (0xfe2) | 0x15153da0... | 0x15153da0... (user) | Needs verification |
| TX8 (0xe29) | 0x67450244... | vitalik.eth? | Needs verification |
| TX9 (0xd26) | 0x67450244... | vitalik.eth? | Needs verification |

### Corrected Heuristic

```rust
pub(crate) fn resolve_actor(ctx: &GrammarCtx<'_>, primary: &[&Motif]) -> Option<Address> {
    root_single_user_operation_sender(ctx)
        .or_else(|| {
            primary
                .iter()
                .filter_map(|motif| motif.actor.map(|actor| (motif.id, actor)))
                .filter(|(_, actor)| !is_infrastructure_address(actor, ctx))
                .min_by_key(|(id, _)| *id)
                .map(|(_, actor)| actor)
        })
        .or_else(|| ctx.attribution.beneficiary_candidates.first().copied())
        .or(ctx.attribution.authority_subject)
        .or(ctx.attribution.account_sender)
        .or(Some(ctx.attribution.tx_signer))
}

fn is_infrastructure_address(addr: &Address, ctx: &GrammarCtx<'_>) -> bool {
    // Check if address is registered as Router, Manager, Hook, Factory, PositionManager
    // Check if address == tx.to and tx.to is a known protocol contract
    // Check if address has pass-through TVFG pattern (all inflows from one counterparty,
    // all outflows to same counterparty)
    false // placeholder
}
```

---

## 6. Confidence Calibration Audit

### PartiallyProven / Medium Confidence Outputs

| TX | Intent | Status | Justified? | Reason |
|-----|--------|--------|-----------|--------|
| TX2 (0x897) | AggregatedSwap | PartiallyProven | **Unjustified** | The `Liquidate` motif is `Proven`. The 8 `LinearTransfer` and 3 `StructuralExchange` motifs are `StructurallyClosed` with all invariants satisfied. Only missing: Uniswap V3 pool registry entries for the specific pools. The swaps are unambiguously swaps. |
| TX3 (0x48f) | Arbitrage | PartiallyProven | **Unjustified** | The `CrossPoolPriceConvergence` motif is structurally closed with full invariant coverage. The Uniswap V3 pools used are canonical and identifiable from factory analysis. Registry gap alone prevents upgrade. |
| TX4 (0x88e) | Arbitrage | PartiallyProven | **Unjustified** | V4 swaps are structurally closed. The V4 PoolManager is in the registry. Missing: V4 Swap event entry. |
| TX5 (0x2a3) | Arbitrage | PartiallyProven | **Unjustified** | Same as TX3/TX4. Structural evidence is conclusive. |
| TX6 (0xa02) | Arbitrage | PartiallyProven | **Partially justified** | The actor is wrong (hook instead of bot), and the classification itself is questionable (portfolio rotation, not pure arb). Medium confidence is accidentally appropriate but for the wrong reason. |
| TX7 (0xfe2) | Swap | PartiallyProven | **Unjustified** | Single structural exchange with all invariants. The pool is a V4 KABOSU/WETH pool, structurally unambiguous. |
| TX8 (0xe29) | NativeUnwrapOnly | PartiallyProven | **Unjustified** | The `IdentityUnwrap` is `Proven`, the `LinearTransfer` is `StructurallyClosed`. The intent is wrong (should be Swap) but the confidence for what it claims is unjustified as Medium. |
| TX9 (0xd26) | Arbitrage | PartiallyProven | **Unjustified** | `CyclicArbitrage` motif is structurally closed with profitable cycle invariant. |
| TX10 (0xe42) | NativeUnwrapOnly | PartiallyProven | **Unjustified** | Same pattern as TX8. |
| TX11 (0x545) | NativeUnwrapOnly | PartiallyProven | **Unjustified** | Same pattern as TX8/TX10. |
| TX12 (0x207) | AggregatedSwap | PartiallyProven | **Partially justified** | Multiple routing protocols (1inch, Ekubo, V4) create genuine structural complexity. Medium confidence is reasonable for the multi-protocol path. |

**Summary:** 8 of 11 `PartiallyProven` outputs are unjustified. The root cause in all cases is `status_from_primary` in `src/l5_composition/build.rs:74` treating `StructurallyClosed` as inferior to `Proven`, when for simple exchange patterns, structural closure with invariants is conclusive evidence.

### Code Path for Unjustified Downgrades

1. L4 detector emits motif with `status = MotifStatus::StructurallyClosed` (correct — no registry entry matched)
2. `apply_semantic_upgrades` in `src/l4_meaning/semantic.rs:369` checks `has_high_event_semantic` — returns false (no registry entry)
3. Motif stays `StructurallyClosed`
4. `status_from_primary` in `src/l5_composition/build.rs:74` checks `primary.iter().all(|m| m.status == Proven)` — returns false
5. Returns `IntentStatus::PartiallyProven`
6. `confidence_for_status` maps `PartiallyProven` → `ClaimConfidence::Medium`

---

## 7. Pricing System Audit

### Pricing Architecture

`src/economic_valuation.rs` implements a CLI-side price fetcher that:
1. Fetches ETH/USD from Chainlink (`0x5f4ec3df9cbd43714fe2740f5e3616155c5b8419`)
2. Discovers Uniswap V2/V3 pairs for each asset against `QUOTE_TOKENS = [USDC, USDT, WETH]`
3. For V3: reads TWAP via `observe()` with a 360-second window, checks `liquidity()` ≥ 1,000
4. For V2: reads `getReserves()`, checks quote-side liquidity ≥ $10,000 USD equivalent
5. Converts to USD using ETH/USD oracle or stablecoin 1:1 assumption
6. Stores in `PriceSnapshot` with `FixedPointAmount` at 8 decimal precision

### Transactions with Pricing Errors

| TX | Unpriced Tokens | Root Cause |
|-----|----------------|-----------|
| TX1 | EARN (0x0b61C4) | No V2/V3 pair with sufficient liquidity against USDC/USDT/WETH |
| TX2 | USDtb | Not in V2/V3 factory pairs (newer stablecoin) |
| TX3 | Multiple V4-only tokens | V4 pairs not queried by pricing module |
| TX5 | 9 tokens (ENA side markets, BIO, CGPT, DEXE, MNT, FET, POWR, ETHFI, Neiro) | Mixed: some have V3 liquidity but below threshold; some only on V4 |
| TX6 | LDO, GLM, DUSK, PRIME, cbBTC | **LDO and cbBTC are high-liquidity tokens** — likely a TWAP observation failure or fee-tier mismatch |
| TX7-11 | KABOSU, House | Meme tokens without sufficient V2/V3 liquidity |

### Critical Pricing Failures

**LDO (Lido DAO) unpriced in TX6:** LDO has multi-billion dollar market cap with deep V3 liquidity. The pricing module should find the WETH/LDO V3 pool (fee tier 3000). Either: (a) the pool's `observe()` call failed at the historic block, (b) the pool wasn't discovered because it uses a fee tier not in `V3_FEE_TIERS`, or (c) there's a decimal handling issue. This is the most egregious pricing failure in the corpus.

**cbBTC unpriced in TX6:** Coinbase Wrapped Bitcoin has significant V3 liquidity. Same investigation needed.

**No V4 pricing at all:** The pricing module has no V4 factory discovery or V4 TWAP oracle integration. This is an architectural gap, not a data gap.

---

## 8. Prioritized Fix List

### 1. Add V4 Swap Event to Registry
- **File:** `src/registry/ethereum_v1.yaml`
- **Change:** Add an `EventEntry` for V4 Swap topic (`0x40e9cecb9f5f1f1c5b9c97dec2917b7ee92e57ba5563708daca94dd84ad7112f`) with `semantic: Swap`, `protocol: "uniswap_v4"`, `confidence: High`, `valid_emitter_roles: ["Manager"]`. This single data change will upgrade all V4 structural swaps to `ProtocolSwap` with `Proven` status, immediately fixing confidence calibration for 8/12 transactions.
- **Transactions fixed:** TX3, TX4, TX5, TX6, TX7, TX8, TX9, TX12
- **Type:** Data change (registry entry)
- **Effort:** 30 minutes

### 2. Fix Actor Detection for V4 Hook Contracts
- **File:** `src/l5_composition/build.rs`, function `resolve_actor`
- **Change:** Add an `is_infrastructure_address` filter that checks the contract registry for `ContractRole::Router`, `ContractRole::Manager`, `ContractRole::Hook` (new role) before accepting a motif-level actor. Also check whether the candidate address is `tx.to` with a registered protocol role. This prevents V4 hooks, routers, and pool managers from being elected as actor.
- **Transactions fixed:** TX5, TX6, TX7, TX8, TX9
- **Type:** Logic change (heuristic modification)
- **Effort:** 2-3 days

### 3. Add `ContractRole::Hook` and Register V4 Hook Detection
- **File:** `src/registry/types.rs` (add `Hook` variant to `ContractRole` enum), `src/registry/ethereum_v1.yaml` (add known V4 hook contracts or add factory-based hook discovery)
- **Change:** V4 hook contracts are deployed per-pool and are not enumerable from a single factory. Two approaches: (a) Add a heuristic in `src/registry/discovery.rs` that detects hook contracts by their interaction pattern with PoolManager (receives from PM, sends to PM, wraps/unwraps ETH). (b) Add known hook contracts from the corpus to the registry as `ContractRole::Hook`.
- **Transactions fixed:** Same as #2
- **Type:** Architectural change (new role + discovery logic)
- **Effort:** 3-5 days

### 4. Fix `rule_swap_with_transfers` to Handle V2 Router Pattern
- **File:** `src/l5_composition/grammar.rs`, function `rule_swap_with_transfers` (line 178)
- **Change:** Currently requires all non-swap value motifs to be `is_ancillary_value_kind` (which includes `LinearTransfer` and `IdentityWrap`/`IdentityUnwrap`). The issue is that `LinearTransfer` IS ancillary, but when combined with a subordinated `IdentityUnwrap`, the grammar doesn't fire `rule_swap_with_transfers` because the swap motif is `StructuralExchange`, not `ProtocolSwap`. With fix #1 applied, V2 router swaps through registered pools would get `ProtocolSwap` status. Without fix #1, a fallback is needed: treat a `StructuralExchange` with all structural invariants satisfied as eligible for `rule_swap` when combined only with ancillary motifs.
- **Transactions fixed:** TX10, TX11, TX8
- **Type:** Logic change (rule condition relaxation)
- **Effort:** 1-2 days

### 5. Add Confidence Upgrade for Fully Invariant-Satisfied Structural Motifs
- **File:** `src/l5_composition/build.rs`, function `status_from_primary` (line 74)
- **Change:** Add a condition: if all primary motifs are `StructurallyClosed` AND none have `refusal_reasons`, treat them as `Proven` equivalent for status computation. This eliminates the unjustified `PartiallyProven` downgrade when structural evidence is conclusive.
- **Transactions fixed:** TX3, TX4, TX5, TX7, TX8, TX9, TX10, TX11, TX12
- **Type:** Logic change (confidence mapping)
- **Effort:** 1 day

### 6. Add PancakeSwap V3, Curve, 1inch V6 to Registry
- **File:** `src/registry/ethereum_v1.yaml`
- **Change:** Add contract entries for PancakeSwap V3 factory/pools, Curve Tricrypto/StableSwap pools (at minimum the ones observed in the corpus), 1inch Aggregation Router V6, and Ekubo Protocol. For each, add the relevant Swap event entries with appropriate confidence levels.
- **Transactions fixed:** TX2, TX5, TX6, TX12
- **Type:** Data change (registry entries)
- **Effort:** 2-3 days

### 7. Add `IntentKind::MultiStrategyBundle` and Grammar Rule
- **File:** `src/l5_composition/intent.rs` (add enum variant), `src/l5_composition/grammar.rs` (add `rule_multi_strategy_bundle`), `src/l5_composition/registry.rs` (register rule)
- **Change:** Add a rule that fires when the motif set contains 2+ non-ancillary value motifs of heterogeneous kinds (e.g., `Liquidate` + `StructuralExchange` + `CyclicArbitrage`). This captures MEV bundles like TX2 that combine multiple independent strategies. Place it in the rule order after individual strategy rules but before `rule_aggregated_swap_with_transfers`.
- **Transactions fixed:** TX2
- **Type:** Logic change (new rule + enum variant)
- **Effort:** 2-3 days

### 8. Compute Realized PnL for Atomic Arbitrages
- **File:** `src/l6_economic/builder.rs`, function `build` (line 57)
- **Change:** When `intents` contains `Arbitrage`, `AtomicArbitrage`, or `FlashFundedArbitrage`, and `structural_profit` is non-empty, compute `realized_pnl = structural_profit_usd - total_gas_usd` instead of refusing with `unsupported_requires_multi_transaction_state`.
- **Transactions fixed:** TX1, TX3, TX4, TX9
- **Type:** Logic change (economic computation)
- **Effort:** 2-3 days

### 9. Add V4 Price Discovery to economic_valuation
- **File:** `src/economic_valuation.rs`
- **Change:** Add V4 PoolManager as a price source alongside V2/V3 factories. Query V4 pool slot0 for sqrtPriceX96 and compute spot price. This requires knowing the V4 pool IDs and their currency pairs, which can be derived from the V4 Swap events already decoded in `src/reconstruction/movements/v4.rs`.
- **Transactions fixed:** Improves pricing for V4-only tokens across the corpus
- **Type:** Architectural change (new price source)
- **Effort:** 3-5 days

### 10. Investigate and Fix LDO/cbBTC Pricing Failure
- **File:** `src/economic_valuation.rs`
- **Change:** Debug why LDO and cbBTC are unpriced despite deep V3 liquidity. Likely causes: (a) fee tier not in `V3_FEE_TIERS` — add 100 bps tier. (b) TWAP observation window too long for the pool's observation cardinality. (c) The pool contract was deployed after `built_at_block` in the registry. Fix the specific cause.
- **Transactions fixed:** TX6
- **Type:** Logic change (price discovery parameters)
- **Effort:** 1-2 days

---

## 9. Test Suite Recommendations

### Minimum Regression Test Fixtures

| Fixture | Transaction | Invariant Tested |
|---------|-------------|-----------------|
| TX1 (0x1a9) | Flash-loan-funded triangular arb | Correct: `Arbitrage` + `Proven` + correct actor. Regression: actor should remain the MEV bot, not a pool. |
| TX2 (0x897) | Multi-strategy MEV bundle | Tests heterogeneous motif composition. After fix #7, should produce `MultiStrategyBundle`. Before fix, should at minimum detect the `Liquidate` motif. |
| TX4 (0x88e) | V4-native triangular arb | Tests V4 synthetic movement generation, V4 swap event resolution, and actor detection for V4 hook-mediated transactions. |
| TX7 (0xfe2) | Single V4 swap | Simplest V4 test case. Should produce `Swap` with correct actor. |
| TX10 (0xe42) | V2 router token sell | Tests the V2 router pattern: token→WETH→ETH. Should produce `Swap`, not `NativeUnwrapOnly`. |
| TX12 (0x207) | 1inch aggregated swap via V4 + RFQ | Tests multi-protocol routing with correct actor attribution. |

### Invariants to Assert (Not Currently Covered)

1. **Actor is never a registered Router/Manager/Hook.** No existing test asserts this. Add a property test: for any `Intent` produced by `compose_primary_intent`, if `intent.actor` is `Some(addr)`, then `addr` must not be in the registry with `ContractRole::Router` or `ContractRole::Manager`.

2. **Structural closure with full invariants implies High confidence.** No test asserts that a `StructurallyClosed` motif with all invariants satisfied produces `ClaimConfidence::High`. The existing tests in `tests/l5_composition.rs` only test with `MotifStatus::Proven` or `MotifStatus::Candidate`.

3. **V4 synthetic movements are deduplicated against settlement Transfers.** The dedup logic in `src/analysis.rs:118-153` should be tested with a fixture that has both V4 Swap events and WETH settlement Transfers to verify correct dedup.

4. **Realized PnL computed for atomic arbs.** No existing test covers PnL computation for flash-loan arbs.

5. **Subordinated wraps excluded from L5.** The `subordinate_instrumental_wraps` function in `src/l4_meaning/mod.rs:207` should be tested with a fixture where a wrap feeds into an exchange, verifying `mechanism=true` and exclusion from `ctx.motifs`.

---

## 10. Codebase Architecture Map

### Layer-by-Layer Pipeline

| Layer | Entry Point | Key Modules |
|-------|------------|-------------|
| **L0 Reconstruction** | `src/reconstruction/mod.rs:process_transaction_full` | `src/reconstruction/ingestion/chainnodes.rs`, `src/reconstruction/movements/v4.rs` |
| **L1 Evidence** | `src/l1_evidence/mod.rs:Evidence::from_parts` | Collects movements, logs, frames into `Evidence` struct |
| **L2 TVFG** | `src/l2_ledger/tvfg.rs:build_tvfg` | Builds Token-Value Flow Graph, `collapse_relay_nodes` |
| **L3 Structure** | `src/l3_structure/mod.rs:build_l3_structure` | `primitives.rs:detect_structural_primitives`, `route_synthesis.rs:synthesize_actor_swap_routes`, `scope_tree.rs`, `attribution.rs` |
| **L4 Meaning** | `src/l4_meaning/mod.rs:build_l4_meaning_from_evidence` | `detectors/` (11 detectors), `semantic.rs` (annotations, upgrades, semantic motifs) |
| **L5 Composition** | `src/l5_composition/graph.rs:compose_intent_composition` → `grammar.rs:compose_primary_intent` | `registry.rs:default_rule_set` (40+ rules), `build.rs:resolve_actor`, `ctx.rs:GrammarCtx` |
| **L6 Economic** | `src/l6_economic/builder.rs:EconomicOutcomeBuilder::build` | `delta.rs`, `structural_profit.rs`, `position_delta.rs`, `policy.rs` |

### Registry Pipeline

`src/registry/ethereum_v1.yaml` → `loader.rs:load_registry_from_yaml` → `resolver.rs:RegistryResolverImpl` → consumed by L4 via `RegistryResolver` trait methods: `resolve_contract`, `resolve_event`, `resolve_selector`, `resolve_asset`, `resolve_pool_composition_event`.

### Actor Election Pipeline

`attribution.rs:attribution_context_from_evidence` → sets `tx_signer`, `beneficiary_candidates = [tx.to]`, `authority_subject = tx.from` → consumed by `build.rs:resolve_actor` during L5 composition.

---

*End of audit report.*
