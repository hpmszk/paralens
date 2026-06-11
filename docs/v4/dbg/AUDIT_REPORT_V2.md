# Paralens Classification Engine — Independent Engineering Audit (V2)

**Date:** 2026-06-07
**Corpus:** 12 transactions (`docs/v4/dbg/transactions/1–12`)
**Codebase:** current working tree (branch `feat/l6-economic-valuation`)
**Method:** Every claim below was checked against (a) the engine's own per-transaction output captured in the corpus files, (b) the analyst ground-truth narratives in those files, and (c) the source at the cited file:line. Where this audit disagrees with the prior `AUDIT_REPORT.md`, the disagreement is called out explicitly under **⚠ Correction to prior audit**.

This document supersedes `AUDIT_REPORT.md`. The prior report is broadly correct on three of its systemic findings (V4 hook actor mis-attribution, the missing V4 Swap event, and the `StructurallyClosed`→`PartiallyProven` confidence collapse) but contains **three material root-cause errors** and **one significant omission** that would mislead an implementer. Those are corrected here.

---

## 1. Executive Summary

Paralens is a deterministic, layered classifier (L0 reconstruction → L1 evidence → L2 TVFG → L3 structure → L4 motifs → L5 intent → L6 economics). The architecture is sound and the L3/L4 structural machinery is genuinely strong: on the two transactions whose shape it was clearly built for — TX1 (flash-loan triangular arb) and TX9 (3-pool V3 cyclic arb) — it produces correct actor, correct intent, and (TX9) complete pricing. TX9 is the only transaction in the corpus that is correct at every layer.

Across the other ten transactions, failures cluster into **four systemic root causes**, all independently verified in code:

1. **Actor election has no infrastructure exclusion and an EOA-only authority boost.** The L3 actor is `scope.actor_candidates.first()` ([primitives.rs](src/l3_structure/primitives.rs) — assigned at 510, 1075, 1202, 1236, 1331, 1430, 1477, 1549, 1981). Candidate ranking ([l3_structure/lib.rs:97](src/l3_structure/lib.rs)) boosts only the literal `tx.from`/`authority_subject` to the front, then orders the rest by net delta. When the economic operator is a **contract** called by an EOA (every MEV bot and aggregator in the corpus), `tx.from` is the EOA and is frequently *not present in the value-bearing scope at all*, so the boost no-ops and a clean two-sided intermediary (V4 hook, router, or LP pool) wins on net delta. `resolve_actor` ([l5_composition/build.rs:101](src/l5_composition/build.rs)) then propagates it with no role-based filter. **Affects TX3, TX5, TX6, TX7, TX12** (wrong actor) and **TX2** (EOA picked, but it's the dispatcher not the profit center). The downstream L6 USD P&L is computed for the wrong address and is meaningless in all six.

2. **Missing registry coverage blocks every structural→protocol upgrade, which cascades into `PartiallyProven`/`Medium`.** `apply_semantic_upgrades` ([l4_meaning/semantic.rs:369](src/l4_meaning/semantic.rs)) only promotes a `StructuralExchange`→`ProtocolSwap`/`Proven` when `has_high_event_semantic(..., Swap)` is true. The **Uniswap V4 Swap topic `0x40e9cecb…` is absent** from the registry (confirmed: no match in [ethereum_v1.yaml](src/registry/ethereum_v1.yaml), although the V4 PoolManager contract *is* registered at line 101). So every V4 swap stays `StructurallyClosed`. `status_from_primary` ([build.rs:74](src/l5_composition/build.rs)) requires **all** primaries `Proven`, so a single `StructurallyClosed` primary forces `PartiallyProven` → `confidence_for_status` → `Medium`. **Affects TX3, TX4, TX5, TX6, TX7, TX12.**

3. **L5 taxonomy is missing whole intent classes**, so multi-strategy and administrative transactions are forced into catch-alls. `IntentKind` ([l5_composition/intent.rs:59](src/l5_composition/intent.rs)) has no variant for an MEV bundle, portfolio rotation, owner/treasury withdrawal, or programmatic DCA. **TX2** (a five-strategy jaredfromsubway bundle) → `AggregatedSwap`; **TX6** (six-token portfolio rotation) → `Arbitrage`; **TX8** (treasury sweep) → `NativeUnwrapOnly`.

4. **L6 unconditionally refuses realized PnL even for self-closing atomic arbs.** [l6_economic/builder.rs:68-81](src/l6_economic/builder.rs) hard-codes `RealizedPnl`/`UnrealizedPnl` into the refusal list with reason `requires_multi_transaction_state`, regardless of whether `extract_structural_profit` already produced a closed-cycle profit. **Affects TX1, TX4, TX9** (and any atomic arb).

A separate **pricing** problem exists but is more subtle than the prior audit stated (see §7): the engine's ETH valuation disagrees with the analysts' block-time reference by ~30–47% on the earlier-block transactions, **but the engine's prices vary correctly across blocks** ($2,295 @ blk 24.92M → $1,594 @ blk 25.26M), so this is *not* a constant stale-cache/"latest block" bug. It requires a pinned-block regression test to settle; the prior audit omitted present-but-wrong pricing entirely and only catalogued absent prices.

**Effort estimate to production-grade for the observed transaction classes:** registry data (V4 Swap event, Curve, PancakeSwap V3, 1inch V6, Ekubo, Crypto.com) ≈ 1–2 weeks; actor election rework (infrastructure exclusion + contract-operator inference) ≈ 1 week; L5 taxonomy + grammar rules ≈ 1–1.5 weeks; L6 atomic-PnL + confidence recalibration ≈ 0.5–1 week; pricing investigation + coverage ≈ 1 week. Total ≈ **5–6.5 person-weeks**.

---

## 2. Per-Transaction Failure Log

Ground truth (GT) from analyst narratives + Etherscan; engine values from the `Paralens Output` block in each file. Severity: **C**ritical / **H**igh / **M**edium / **L**ow.

| TX | GT intent | GT actor | Engine intent / status / conf | Engine actor | Correct? | Key divergences (sev) |
|----|-----------|----------|-------------------------------|--------------|----------|----------------------|
| 1 `0x1a9` | Flash-loan triangular arb | MEV bot `0x782f…3d4` | Arbitrage / Proven / High | `0x782f…3d4` ✓ | intent✓ actor✓ | realized PnL refused though atomic (M); EARN unpriced (M); ETH USD ~$2,338 vs GT ~$1,592 (H) |
| 2 `0x897` | MEV bundle: 1 liquidation + 3 arbs + 1 dir. swap | jared bot `0x1f2F10D1` (EOA `0xae2F…`) | AggregatedSwap / PartiallyProven / Medium | `0xae2F…aE13` (EOA) | intent✗ actor✗ | bundle collapsed to swap (H); actor is EOA dispatcher not bot (H); P&L shows −$0.68 on a profitable tx (H); 6 unpriced incl. aTokens/debt tokens (M) |
| 3 `0x48f` | V3/V4 cross-pool convergence arb | MEV bot `0xBdb3ba9f…` | Arbitrage / PartiallyProven / Medium | `0xb3Bd4CbC…` (V4 hook) | intent~ actor✗ | hook elected actor (C); USD outcome meaningless (C); conf should be high (M); LIT/SPK/0x57e1 unpriced (M) |
| 4 `0x88e` | V4-native triangular arb | solver `0x824520ad…` | Arbitrage / PartiallyProven / Medium | `0x824520ad…` ✓ | intent✓ actor✓ | net profit netted to ~$0 (0.000238 ETH lost) — V4 wrap/unwrap wash (H); conf should be high (M); PnL refused (M) |
| 5 `0x2a3` | Multi-market arb (13 pairs, V2/V3/V4/Pcake) | MEV bot `0xBdb3ba9f…` | Arbitrage / PartiallyProven / Medium | `0xaaae0295…` (hook) | intent~ actor✗ | hook elected actor (C); 9 unpriced (M); conf (M) |
| 6 `0xa02` | Portfolio rotation / inventory liquidation (V2/V3/V4/Curve/Crypto.com) | MEV bot `0xBdb3ba9f…` | Arbitrage / PartiallyProven / Medium | `0x4eB999B8…` (TRAC/WETH hook) | intent✗ actor✗ | hook elected actor (C); should be portfolio rotation not arb (H); **LDO unpriced despite multi-B mcap** (H); Curve/Crypto.com unregistered (M) |
| 7 `0xfe2` | Programmatic DCA buy (Neiro), 1 of 7,741 | DCA contract `0x278d858f…` | Swap / PartiallyProven / Medium | `0x15153Da0…` (**LP pool**) | intent~ actor✗ | LP pool elected actor (C); economics = pool fee not accumulation (H); conf (M); no DCA taxonomy (M) |
| 8 `0xe29` | Owner treasury sweep (unwrap + send to owner) | MEV bot `0x6745…9c4` | NativeUnwrapOnly / PartiallyProven / Medium | `0x6745…9c4` ✓ | intent✗ actor✓ | no OwnerWithdrawal/TreasurySweep kind (H); unwrap is mechanism not intent (H); ETH USD ~$2,295 vs GT ~$1,596 (H) |
| 9 `0xd26` | V3 cyclic arb (WETH→USDT→WBTC→WETH) | MEV bot `0x6745…9c4` | Arbitrage / PartiallyProven / Medium | `0x6745…9c4` ✓ | intent✓ actor✓ pricing✓ | **only fully-correct tx**; conf should be Proven/High (M); atomic PnL refused (M) |
| 10 `0xe42` | User token sell via V2 router (Vitalik sells KABOSU) | vitalik.eth | NativeUnwrapOnly / PartiallyProven / Medium | vitalik.eth ✓ | intent✗ actor✓ | **V2 swap not detected at L3** → only LinearFlow+Residual (H); should be Swap (H); ETH USD ~$2,314 vs GT ~$1,594 (H) |
| 11 `0x545` | User token sell via V2 router (Vitalik sells House) | vitalik.eth | NativeUnwrapOnly / PartiallyProven / Medium | vitalik.eth ✓ | intent✗ actor✓ | same as TX10 (H); House unpriced (M); ETH USD inflated (H) |
| 12 `0x207` | User stablecoin swap via 1inch V6 (RFQ + V4 + Ekubo) | user `0x790F11…` | AggregatedSwap / PartiallyProven / Medium | `0x329C987C…` (1inch exec contract) | intent✓ actor✗ | routing intermediary elected actor (C); Ekubo/1inch-Fusion unregistered (H); BBTC unpriced (M); conf (M) |

**Distribution:** L6 pricing issues 9/12 · actor mis-attribution 6/12 · unjustified `PartiallyProven` 9/12 · intent wrong 5/12 · L3 structural miss 2/12 (TX10/11) · L0–L2 no observed failures.

---

## 3. Pipeline Architecture Map (verified)

| Layer | Entry point | Key code | Output it owns |
|-------|-------------|----------|----------------|
| L0 Reconstruction | `reconstruction/mod.rs` | `ingestion/chainnodes.rs`, `movements/v4.rs`, `gas_accounting.rs` | movements, frames, gas |
| L1 Evidence | `l1_evidence/mod.rs` | — | `Evidence` (movements, attributed logs, non-value events) |
| L2 TVFG | `l2_ledger/tvfg.rs` | `collapse_relay_nodes`, lane equivalence (recent commits) | token-value flow graph (nodes=addresses w/ deltas, edges=transfers) |
| L3 Structure | `l3_structure/lib.rs` | `scope_tree.rs:actor_candidates`, `lib.rs:rank_scope_actor_candidates` (97), `primitives.rs:detect_*`, `route_synthesis.rs`, `attribution.rs:attribution_context_from_evidence` (31) | scopes, primitives, **`primitive.actor`** |
| L4 Meaning | `l4_meaning/mod.rs` | `detectors/*` (each sets `actor: primitive.actor`), `semantic.rs:apply_semantic_upgrades` (369), `mod.rs:subordinate_instrumental_wraps` | motifs + status (`StructurallyClosed`/`Proven`) |
| L5 Composition | `l5_composition/graph.rs` → `grammar.rs:compose_primary_intent` | `registry.rs:default_rule_set`, `build.rs:resolve_actor` (101) / `status_from_primary` (74) / `confidence_for_status` (91) | `Intent` + actor + status/confidence |
| L6 Economic | `l6_economic/builder.rs:build` (57) | `delta.rs:extract_inventory_deltas`, `structural_profit.rs`, `position_delta.rs`, valuation in `economic_valuation.rs` | inventory deltas, priced USD, refusals |

**Actor data-flow (the single most important path to understand):**
`attribution_context_from_evidence` sets `beneficiary_candidates = [tx.to]`, `authority_subject`/`tx_signer = tx.from`, `account_sender = None` ([attribution.rs:31-37](src/l3_structure/attribution.rs)) → `scope_tree.rs:actor_candidates(component, tvfg)` builds per-scope candidate lists from edge participants → `rank_scope_actor_candidates` ([lib.rs:97](src/l3_structure/lib.rs)) boosts `authority` to front *iff present*, then partitions zero-delta to the end → each primitive takes `scope.actor_candidates.first()` → each L4 detector copies `actor: primitive.actor` → `resolve_actor` returns the lowest-motif-id primary actor with no role filter.

---

## 4. Failure Catalog (grouped by root cause)

### FM-1 — Actor election picks infrastructure intermediaries · **Actor Attribution · Critical**
- **TXs:** 3, 5, 6, 7, 12 (wrong); 2 (EOA dispatcher rather than bot). 5/12 hard wrong.
- **Code:** ranking [l3_structure/lib.rs:97-139](src/l3_structure/lib.rs); per-primitive `actor: scope.actor_candidates.first()` [primitives.rs:510…1981](src/l3_structure/primitives.rs); no filter in [build.rs:101](src/l5_composition/build.rs).
- **Mechanism (verified):** The authority boost at lib.rs:108-115 only promotes `tx.from`. In TX3/5/6 the operator is the MEV **contract** `0xBdb3ba9f…` called by EOA `0x5B43453F`; `tx.from` is the EOA, which does not participate in the convergence/exchange scope's edges, so the boost finds no match. The remaining candidates {bot, hook, PoolManager} are ordered by net delta (lib.rs:117-137). A V4 hook has a clean two-sided delta (gives WETH, takes token) and outranks the bot. TX7 elects the **LP pool** `0x15153Da0…` the same way (EOA trigger not in scope, pool has clean delta). TX12 elects the **1inch execution contract** `0x329C987C…`. There is no check anywhere for `ContractRole::{Router, Manager, Pool, PositionManager, Aggregator, Settlement}`.
- **⚠ Correction to prior audit:** `AUDIT_REPORT.md` §5 attributes this to `decompose_consecutive_exchange_legs` setting the actor to "the `from` of the first edge." That is not the operative mechanism — every primitive (including the `CrossPoolPriceConvergence` that is the *primary* motif in TX3/5/6) takes `scope.actor_candidates.first()`, and the ordering is decided by `rank_scope_actor_candidates`. The fix must target candidate ranking + a role exclusion, not one leg-decomposition function.
- **Correct behavior:** exclude addresses whose registry role is infrastructure (`Router/Manager/Pool/Factory/PositionManager/Aggregator/Settlement`) and addresses with a pass-through TVFG signature (all inflow from one counterparty, all outflow to the same) from actor candidacy; when `tx.to` is itself a contract that re-dispatches, infer the operating contract (the address that nets the residual profit / initiates the swap subcalls) rather than the EOA.

### FM-2 — Missing V4 Swap event blocks protocol upgrade · **Registry Gap · High**
- **TXs:** 3, 4, 5, 6, 7, 12.
- **Code/registry:** V4 PoolManager registered at [ethereum_v1.yaml:101](src/registry/ethereum_v1.yaml); V4 Swap topic `0x40e9cecb9f5f1f1c5b9c97dec2917b7ee92e57ba5563708daca94dd84ad7112f` **absent** (no grep hit). Upgrade gate: [semantic.rs:379](src/l4_meaning/semantic.rs).
- **Effect:** V4 swaps remain `StructuralExchange`/`StructurallyClosed`; cascades to FM-6.
- **Fix:** add `EventEntry { topic0: 0x40e9cecb…, protocol: uniswap_v4, semantic: Swap, valid_emitter_roles: [Manager], confidence: High }`.

### FM-3 — V2 user-sell exchange not detected at L3 · **Structural Recognition · High**
- **TXs:** 10, 11.
- **Evidence:** TX10 engine output: `primitives = [LinearFlow scope_id=1, Residual scope_id=6]`, `motifs = [IdentityUnwrap(Proven), LinearTransfer(StructurallyClosed)]`. There is **no `ExchangeLeg`, no `StructuralExchange`** — the KABOSU→WETH swap is in a `Residual`. TX11 identical (plus an `ApprovalGrant`).
- **⚠ Correction to prior audit:** `AUDIT_REPORT.md` FM-5 claims "the engine sees one `StructuralExchange` motif (the V2 swap)" and that the failure is in `rule_swap`'s `value_motifs().len()==1` condition at L5. **The engine output contradicts this**: no exchange motif is ever produced, so no L5 rule about exchanges could have run. The prior audit also asserts the V2 swap "is not in the registry"; in fact the **V2 router (`0x7a25…488D`, line 36) and the V2 Swap topic `0xd78ad95f…` (line 607) ARE registered**, and V2 exchange detection demonstrably works in TX1 (which produces `StructuralExchange` + `StructuralMultiHopExchange` on V2 pools). The real defect is upstream in L3: the exchange-leg pairing fails for the *user-sell-via-router-then-unwrap* shape (token in from EOA at one node, WETH out to the router which then unwraps to native ETH for the EOA), so the KABOSU leg never pairs with the WETH leg and lands in `Residual`. Likely interaction with relay-collapse / ETH↔WETH lane equivalence (cf. recent commits `relax relay collapse predicate`, `add ETH/WETH lane equivalence`). This is the highest-value L3 bug to reproduce with a unit fixture.
- **Correct behavior:** the pool node (KABOSU in, WETH out) must form an `ExchangeLeg`; the trailing WETH→ETH must be subordinated as a mechanism wrap; L5 must yield `Swap`.

### FM-4 — Multi-strategy bundle collapsed to a single intent · **Intent Composition / Taxonomy · High**
- **TXs:** 2 (liquidation+3 arbs+swap → `AggregatedSwap`); 6 (portfolio rotation → `Arbitrage`).
- **Code:** `IntentKind` lacks `MevBundle`/`MultiStrategyBundle`/`PortfolioRotation` ([intent.rs:59](src/l5_composition/intent.rs)); grammar evaluates rules in priority order ([l5_composition/registry.rs:default_rule_set]) and falls through to the aggregated-swap / arbitrage-from-convergence rule. In TX2 the `Liquidate` motif (id=15) is `Proven` but is relegated to *secondary*; the heterogeneous set (Liquidate + 3 exchange routes + directional swap) has no matching rule.
- **Correct behavior:** a rule that fires when ≥2 non-ancillary value motifs of heterogeneous kinds coexist (Liquidate + exchange + cycle) → `MevBundle`; a rule for one actor selling N distinct tokens and buying M distinct tokens with no same-asset profit cycle → `PortfolioRotation`.

### FM-5 — `StructurallyClosed` forced to `PartiallyProven`/`Medium` · **Confidence Calibration · Medium (High user impact)**
- **TXs:** 3, 4, 5, 7, 9, 10, 11, 12 (and 6, accidentally appropriate).
- **Code:** [build.rs:74-89](src/l5_composition/build.rs) returns `Proven` only if **all** primaries are `MotifStatus::Proven`; any `StructurallyClosed` → `PartiallyProven` → `Medium` ([build.rs:91-99](src/l5_composition/build.rs)).
- **Mechanism:** structural closure with all invariants satisfied (edge closure, ordered execution, lane neutrality, profitable-cycle) is conclusive; the only thing missing is a registry *name* for the protocol. TX9 is the proof: a fully closed, fully priced V3 cyclic arb still reports `PartiallyProven/Medium` purely because `CyclicArbitrage` has no registry-backed protocol event.
- **Correct behavior:** treat a `StructurallyClosed` primary with empty `refusal_reasons` and satisfied invariants as `Proven`-equivalent for status; keep the structural-vs-protocol distinction as a *provenance* field, not a confidence penalty.

### FM-6 — Atomic realized PnL refused · **Economic Accounting · Medium**
- **TXs:** 1, 4, 9.
- **Code:** [builder.rs:68-81](src/l6_economic/builder.rs) — `RealizedPnl`/`UnrealizedPnl` are added to `unsupported_accounting_claims` and converted to refusals unconditionally, even though `extract_structural_profit` (line 66) already computed the closed-cycle profit.
- **Correct behavior:** when the intent is an arbitrage kind and `structural_profit` is non-empty (single-tx open+close), emit `realized_pnl = structural_profit_usd − gas_usd`.

### FM-7 — V4 wrap/unwrap profit netted to zero · **Economic Accounting · High**
- **TX:** 4 (engine reports `+0.00000000 ETH usd=$0.00000340` for a real `0.000238 ETH` (~$0.38) profit).
- **Suspected cause:** V4 flash-accounting produces a near-symmetric ETH-in/ETH-out for the solver; `extract_inventory_deltas` ([l6_economic/delta.rs]) appears to net the wrap and unwrap so the residual profit is lost. Needs a delta-tracing fixture on TX4. (Recent commit "normalize V4 native ETH to Erc20(WETH)" may be related — re-run TX4 against current tree before fixing.)

### FM-8 — Aggregator/exotic-AMM protocols unregistered · **Registry Gap · Medium/High**
- Curve TokenExchange / tricrypto (TX6), PancakeSwap V3 pools (TX2, TX5), 1inch Aggregation Router V6 + Fusion `OrderFilled` RFQ (TX12), Ekubo Core ×2 with proprietary event encoding (TX12), Crypto.com LP (TX6). Each leaves swaps `StructurallyClosed` and feeds FM-5.

### FM-9 — Missing administrative & DCA taxonomy · **Taxonomy Gap · High/Medium**
- TX8 owner treasury sweep → `NativeUnwrapOnly` (no `OwnerWithdrawal`/`TreasurySweep`); TX7 programmatic DCA → `Swap` (no behavioral kind; only surfaceable with cross-tx context — 7,741 identical calls).

---

## 5. Actor Detection Audit

**Pipeline:** EOA/authority captured in `attribution_context_from_evidence` → per-scope `actor_candidates` from TVFG edge participants → `rank_scope_actor_candidates` (authority-to-front, then zero-delta-to-back) → `primitive.actor = first()` → motif copies it → `resolve_actor`.

**Failure surfaces observed:**
| Pattern | TX | Wrongly elected | Should be | Why it wins |
|---------|----|-----------------|-----------|-------------|
| V4 hook intermediary | 3,5,6 | hook (`0xb3Bd4CbC`,`0xaaae0295`,`0x4eB999B8`) | bot `0xBdb3ba9f` | clean 2-sided delta; EOA authority absent from scope |
| LP pool | 7 | pool `0x15153Da0` | DCA contract `0x278d858f` | pool has nonzero delta; trigger-EOA absent |
| Aggregator exec contract | 12 | `0x329C987C` | user EOA `0x790F11` | intermediary holds temp custody w/ clean delta |
| EOA dispatcher vs bot | 2 | EOA `0xae2F…` | bot `0x1f2F10D1` | authority boost promotes EOA, but bot is profit center |

**Correct heuristic (specification):**
1. Build candidates, then **exclude** any address resolving to `ContractRole ∈ {Router, Manager, Pool, Factory, PositionManager, Aggregator, Settlement, Vault(when pass-through)}`, plus any address with a *pass-through signature* (∀ inflow from one counterparty ∧ ∀ outflow to the same counterparty, net≈0 per lane).
2. Prefer the address that retains residual profit (max positive net in the cycle's start asset) when the intent is an arbitrage/bundle.
3. Authority boost should consider the **operating contract**, not only `tx.from`: if `tx.to` is a contract that re-dispatches into the value scopes, treat `tx.to` (and any single contract that originates the swap subcalls) as an eligible authority.
4. Add the invariant test from §9.

These are filters/ordering changes in `rank_scope_actor_candidates` ([lib.rs:97](src/l3_structure/lib.rs)) and a guard in `resolve_actor` ([build.rs:101](src/l5_composition/build.rs)); they require the resolver be threaded into L3 (it already is in L4 via `RegistryResolver`).

---

## 6. Confidence Calibration Audit

All 9 non-trivial `PartiallyProven/Medium` outputs traced. **Justified: 1 (TX12, genuine multi-protocol opacity from Ekubo). Unjustified: 8.** Path for the unjustified ones is identical: detector emits `StructurallyClosed` (correct, no registry event) → `apply_semantic_upgrades` no-ops (no `High` Swap semantic) → `status_from_primary` sees a non-`Proven` primary → `PartiallyProven` → `Medium`.

| TX | Verdict | Blocker |
|----|---------|---------|
| 3,4,5 | Unjustified | V4 Swap event missing (FM-2) |
| 7 | Unjustified | V4 swap event + actor (pool) |
| 9 | Unjustified | `CyclicArbitrage` has no protocol event; fully closed+priced |
| 10,11 | Unjustified | exchange not detected (FM-3); even the unwrap is fully proven |
| 12 | Justified | Ekubo proprietary events genuinely unresolved |

Fix FM-5 + FM-2 upgrades TX3/4/5/7/9 to `Proven/High`; fix FM-3 upgrades TX10/11.

---

## 7. Pricing System Audit

`economic_valuation.rs` fetches ETH/USD from Chainlink `latestRoundData` and discovers V2/V3 pairs against `QUOTE_TOKENS = [USDC, USDT, WETH]` ([line 34](src/economic_valuation.rs)), V3 fee tiers `[500, 3000, 10000]` (line 33), `MIN_V3_RAW_LIQUIDITY=1000` (35), `MIN_V2_QUOTE_LIQUIDITY_USD=10_000` (36), 360s TWAP (38). It is called with the **transaction block** (`reconstruction.block_number`, [analysis.rs:233](src/analysis.rs)) — so block selection is wired correctly.

**(A) Absent prices (coverage gaps), confirmed from unpriced lists:**
| Token | TX | Likely cause |
|-------|----|--------------|
| EARN | 1 | thin V2/V3 quote liquidity |
| KABOSU, House | 7–11 | meme-token liquidity below threshold (KABOSU *is* priced in TX10, unpriced elsewhere → threshold/cardinality sensitivity) |
| LDO, GLM, DUSK, PRIME, cbBTC | 6 | **LDO unpriced is indefensible** (deep V3 liquidity) → fee-tier/TWAP-cardinality/observe() failure, not absence; investigate first |
| BBTC | 12 | BTC-pegged, deterministic price; WBTC priced but BBTC not → asset-mapping gap |
| 9 ENA/BIO/CGPT/… | 5 | mix of below-threshold and V4-only liquidity |
| USDtb, aTokens, debt tokens | 2 | new stablecoin + non-market synthetic Aave instruments |

**(B) Present-but-incorrect prices — OMITTED by the prior audit.** Internal ETH price implied by engine deltas vs analyst block-time reference:
| TX | block | engine $/ETH | analyst $/ETH | Δ |
|----|-------|--------------|---------------|---|
| 8 | 24,916,016 | 2,295 | ~1,596 | +44% |
| 1 | 24,985,205 | 2,338 | ~1,592 | +47% |
| 11 | 25,000,520 | 2,314 | ~1,594 | +45% |
| 10 | 25,000,709 | 2,314 | ~1,594 | +45% |
| 7 | 25,195,439 | 2,014 | ~1,596 | +26% |
| 9 | 25,263,075 | **1,594** | ~1,590 | ~0% ✓ |

The engine's ETH price is **internally consistent as a declining time series** and matches the analyst exactly at the latest block (TX9). This **rules out** a constant "latest-block"/stale-cache bug (which would give one flat value). Two hypotheses remain, and the audit cannot adjudicate without a controlled read: (i) the analysts' Etherscan USD figures reflect a *different* timestamp than block time (Etherscan token-USD columns sometimes show view-time price), in which case the engine is right; or (ii) `latestRoundData` / pool reads against the configured `price_rpc_url` are resolving partially to head state on the earlier blocks. **Action:** add a regression test pinning Chainlink ETH/USD at a known historical block (e.g., 24,985,205) and assert the value; this settles (i) vs (ii) deterministically. Until settled, treat all USD magnitudes on pre-25.26M-block transactions as suspect.

---

## 8. Motif / L5 Taxonomy Gaps

**Registry entries to add** (data): V4 Swap topic `0x40e9cecb…` (Manager-emitted, High); Curve `TokenExchange(address,uint256,uint256,uint256,uint256)` + tricrypto pools; PancakeSwap V3 factory/pools (same Swap sig `0xc42079f9…`, different deployer); 1inch Aggregation Router V6 (`ContractRole::Aggregator`) + Fusion `OrderFilled` (semantic `Swap`/new `RfqFill`); Ekubo Core ×2 (proprietary encoding — needs a decoder, not just a topic); Crypto.com LP pool; a new `ContractRole::Hook` (and populate known hooks or detect them structurally).

**`IntentKind` variants to add** ([intent.rs:59](src/l5_composition/intent.rs)):
| New kind | Distinguishing precondition | Closest existing (why it fails) | Example |
|----------|----------------------------|--------------------------------|---------|
| `MevBundle` / `MultiStrategyBundle` | ≥2 heterogeneous non-ancillary value motifs (Liquidate+exchange+cycle) | `AggregatedSwap` (implies one user trade across venues) | TX2 |
| `PortfolioRotation` | 1 actor sells N distinct tokens & buys M, no same-asset profit cycle | `Arbitrage` (no convergence/cycle intent) | TX6 |
| `OwnerWithdrawal` / `TreasurySweep` | tx.from owns target contract; output sweeps full balance to owner; zero residual | `NativeUnwrapOnly` (unwrap is mechanism) | TX8 |
| `Swap` correctly applied to V2 user-sell | single exchange + ancillary wrap/transfer | currently `NativeUnwrapOnly` via FM-3 | TX10,11 |
| `CyclicArbitrageWithRealizedPnl` (or flag on `Arbitrage`) | closed cycle, non-zero structural profit, single tx | `Arbitrage` (no PnL signal to L6) | TX1,9 |
| `ProgrammaticDcaAccumulation` | repeated identical selector/contract across blocks | `Swap` | TX7 (needs cross-tx) |
| `AggregatedSwap` w/ correct actor | aggregator route, actor=user EOA | label OK, actor wrong (FM-1) | TX12 |
| `UniswapV4JitLiquidity` | `ModifyLiquidity` add+remove around a `Swap`, same block | — | none in corpus (forward-looking) |

Note `IntentKind` already contains `AtomicArbitrage` and `FlashFundedArbitrage` (intent.rs:86-87) but the grammar never emits them — TX1 (a flash-funded arb) is labeled plain `Arbitrage`. Wiring these existing variants is part of the FM-6 fix.

---

## 9. Regression Test Plan (minimum fixtures + currently-missing assertions)

| Fixture | TX | Layer(s) | Invariant asserted |
|---------|----|---------|--------------------|
| flash-loan arb | 1 `0x1a9` | L4/L5/L6 | `Arbitrage` + actor=bot + realized_pnl computed (FM-6) |
| MEV bundle | 2 `0x897` | L5 | heterogeneous motifs → `MevBundle`; actor=bot not EOA |
| V3/V4 convergence | 3 `0x48f` | L3/L5 | actor=bot (hook excluded); after V4 event added → `Proven` |
| V4-native arb | 4 `0x88e` | L6 | net profit ≈ 0.000238 ETH, **not** netted to 0 (FM-7) |
| V4 hook actor | 6 `0xa02` | L3 | elected actor ∉ {Router,Manager,Pool,Hook}; LDO priced |
| single V4 swap | 7 `0xfe2` | L3/L5 | actor=DCA contract (LP pool excluded); `Swap`/`Proven` |
| treasury sweep | 8 `0xe29` | L5 | `OwnerWithdrawal`/`TreasurySweep`, not `NativeUnwrapOnly` |
| V3 cyclic arb | 9 `0xd26` | all | full-correct golden; `Proven/High`; realized_pnl emitted |
| V2 user sell | 10 `0xe42` | L3/L5 | `ExchangeLeg` produced (FM-3); intent `Swap` |
| 1inch aggregated | 12 `0x207` | L3/L5 | actor=user EOA; AggregatedSwap retained |
| pricing pin | 1 @ blk 24,985,205 | L6 | Chainlink ETH/USD == known historical value (§7) |

**Assertions absent from the repo today:** (1) "actor is never a registered `Router/Manager/Pool/Hook`" property test; (2) `StructurallyClosed`+all-invariants ⇒ `Proven/High`; (3) realized PnL for atomic closed cycles; (4) V4 synthetic-movement dedup vs settlement transfers; (5) `subordinate_instrumental_wraps` correctly subordinates a router unwrap in a user-sell (FM-3).

---

## 10. Prioritized Engineering Roadmap (Impact × Frequency ÷ Cost)

| # | Change | File · fn | Type | Fixes | Cost | Gain |
|---|--------|-----------|------|-------|------|------|
| 1 | Add V4 Swap event `0x40e9cecb…` (+Manager role) | `ethereum_v1.yaml` | Data | 3,4,5,6,7,12 | 0.5d | upgrades 6 tx structural→protocol; unblocks FM-5 |
| 2 | `StructurallyClosed`+no-refusals ⇒ `Proven` for status | `build.rs:status_from_primary` (74) | Logic | 3,4,5,7,9,10,11,12 | 1d | corrects 8 confidence outputs |
| 3 | Actor: exclude infra roles + pass-through; infer operating contract | `l3_structure/lib.rs:rank_scope_actor_candidates` (97), `build.rs:resolve_actor` (101) | Logic | 2,3,5,6,7,12 | 3–4d | fixes 6 actor + their L6 |
| 4 | Reproduce & fix V2 user-sell exchange miss | `l3_structure/primitives.rs` (leg pairing), relay-collapse/lane-equiv | Logic | 10,11 | 2–3d | recovers `Swap` for V2 sells |
| 5 | Realized PnL for atomic arbs | `l6_economic/builder.rs:build` (68-81) | Logic | 1,4,9 | 1–2d | enables PnL on closed cycles |
| 6 | Fix V4 wrap/unwrap profit netting | `l6_economic/delta.rs` | Logic | 4 | 1–2d | correct arb profit |
| 7 | `MevBundle` + `PortfolioRotation` kinds + rules | `intent.rs`, `grammar.rs`, `l5_registry` | Logic | 2,6 | 2–3d | correct intent for bundles |
| 8 | `OwnerWithdrawal`/`TreasurySweep` kind + rule | `intent.rs`, `grammar.rs` | Logic | 8 | 1–2d | correct admin intent |
| 9 | Registry: Curve, PancakeSwap V3, 1inch V6+Fusion, Crypto.com | `ethereum_v1.yaml` | Data | 2,5,6,12 | 2–3d | protocol attribution |
| 10 | Pricing: pin-block regression test; then fix root cause | `economic_valuation.rs`, tests | Logic | 1,7,8,10,11 | 1–2d | correct USD magnitudes |
| 11 | Pricing coverage: LDO/cbBTC fee-tier+cardinality; BBTC asset map; V4 spot fallback | `economic_valuation.rs` | Logic | 6,12,3,5 | 3–5d | fewer unpriced |
| 12 | Ekubo event decoder | new decoder + registry | Arch | 12 | 3–5d | resolves last opaque legs |

**Quick wins first:** #1 (0.5d) + #2 (1d) together correct the confidence on 8/12 transactions and the protocol attribution on 6/12 — the single highest impact-per-cost slice. #3 is the highest absolute-impact fix (six wrong actors → meaningful L6).

---

## Appendix A — Corrections to the prior `AUDIT_REPORT.md`

1. **FM-5 root cause (V2 user-sell) is wrong.** Prior audit: failure is in `rule_swap`'s `value_motifs().len()==1` check at L5, and "the V2 pool is not in the registry." Reality: the engine produces **no exchange motif at all** for TX10/11 (only `LinearFlow`+`Residual`), so no L5 swap rule executes; and the **V2 router + Swap topic are registered** (yaml lines 36, 607) and work in TX1. The defect is L3 exchange-leg pairing for the router+unwrap shape (§4 FM-3).
2. **Actor root cause is mislocated.** Prior audit pins it on `decompose_consecutive_exchange_legs:1286`. The operative code is `rank_scope_actor_candidates` ([lib.rs:97](src/l3_structure/lib.rs)) feeding `scope.actor_candidates.first()` into *every* primitive — including the `CrossPoolPriceConvergence` that is the primary motif in the three hook-misattributed transactions (§4 FM-1, §5).
3. **Pricing audit omitted present-but-wrong prices.** Prior audit only catalogued absent prices. The systematic ETH-USD discrepancy (+26–47% on earlier blocks, exact at the latest) is the larger and undiagnosed issue (§7).
4. **Minor:** prior audit's FM-6 fix references emitting PnL for `AtomicArbitrage`/`FlashFundedArbitrage`; those `IntentKind` variants exist but are never produced by the grammar, so the fix must also wire them (or gate on `structural_profit` regardless of label) (§8).

Prior audit findings **confirmed correct:** V4 Swap event genuinely missing; `status_from_primary` all-`Proven` requirement; `resolve_actor` fallback chain; `confidence_for_status` mapping; L6 unconditional PnL refusal; `ContractRole` has no `Hook`; LDO/cbBTC unpriced despite being major tokens.

*End of audit.*
