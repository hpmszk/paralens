# L5 Intent Composition — Revised Architecture

## Problem with the Current Design

The v1 grammar is a 60-line chain of `.or_else()` calls on free functions. Every new
strategy requires editing that central dispatch. The classification helpers (`is_exchange_kind`,
`is_ancillary_value_kind`, …) are scattered globals with no cohesion. There is dead/debug code
in production (`dbg!`, commented blocks). The v2 graph is a thin wrapper that adds one special
case and delegates everything else back to v1.

---

## Guiding Principles

1. **Open/Closed**: add a rule by dropping a new file; never touch the dispatch core.
2. **Explicit priority**: rule ordering is data, not code position.
3. **Fragment-first**: every rule produces `Fragment`s; the v1 `Intent` is a derived projection.
4. **Testability**: each rule is a plain struct with no global state—unit-testable in isolation.
5. **Observability**: every rule carries a name and version that survive into provenance.
6. **No runtime allocation surprises**: `MotifQuery` is zero-cost iterator composition.

---

## Module Layout

```
l5/
├── mod.rs               ← public API: compose_intents(), compose_intent_composition()
├── intent.rs            ← Intent, IntentComposition, IntentFragment, IntentKind, … (unchanged)
├── ctx.rs               ← GrammarCtx + MotifQuery (rich query DSL)
├── classify.rs          ← pure MotifKind → bool functions (was scattered globals)
├── rule.rs              ← GrammarRule trait + RuleSet + MatchResult
├── build.rs             ← IntentBuilder (replaces GrammarCtx::build_intent)
├── registry.rs          ← default_rule_set() — the ordered list, the only place order lives
└── rules/
    ├── mod.rs
    ├── control.rs       ← reverted, multi-user-unsupported, non-economic, fallback
    ├── transfer.rs      ← simple_transfer, batch_transfer, wrap, unwrap
    ├── swap.rs          ← swap, swap_with_transfers, aggregated_swap, exchange_route
    ├── arbitrage.rs     ← arbitrage, convergence, cycle, liquidation_arb
    ├── defi.rs          ← lending, liquidity, repay, borrow, bridge, leveraged
    ├── nft.rs           ← nft_sale, nft_purchase
    └── approval.rs      ← approval_only, approval_and_action
```

---

## Core Trait

```rust
// rule.rs

/// A single pattern-match step in the ordered grammar.
///
/// Implementations are plain structs with no mutable state.
/// The blanket `Send + Sync` bound lets the rule set be shared across threads.
pub trait GrammarRule: Send + Sync + 'static {
    /// Human-readable name surfaced in provenance and tracing.
    fn name(&self) -> &'static str;

    /// Semver-style monotone version; increment when match semantics change.
    fn version(&self) -> u32 { 1 }

    /// Try to match the current motif set.
    ///
    /// Returns `None` to pass control to the next rule.
    /// Returns `Some(MatchResult)` to claim the transaction.
    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult>;
}

/// What a successful rule produces.
pub struct MatchResult {
    /// The canonical kind for the primary fragment.
    pub kind: IntentKind,
    /// Motifs that *define* this intent.
    pub primary: Vec<MotifId>,
    /// Motifs that *contextualize* this intent without defining it.
    pub secondary: Vec<MotifId>,
    /// Override the status derived from primary motifs (e.g. force Proven).
    pub status_override: Option<IntentStatus>,
    /// Override the actor derived from motifs.
    pub actor_override: Option<Address>,
    /// Additional fine-grained fragments (arbitrage sub-legs, etc.).
    /// If empty, the single primary fragment is used as the sole fragment.
    pub extra_fragments: Vec<FragmentSpec>,
}

pub struct FragmentSpec {
    pub kind: IntentKind,
    pub primary: Vec<MotifId>,
    pub secondary: Vec<MotifId>,
    pub actor_override: Option<Address>,
}
```

---

## RuleSet

```rust
// rule.rs  (continued)

pub struct RuleSet {
    rules: Vec<Box<dyn GrammarRule>>,
}

impl RuleSet {
    pub fn builder() -> RuleSetBuilder { RuleSetBuilder::default() }

    /// Evaluate rules in priority order. First match wins.
    pub fn evaluate(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        self.rules.iter().find_map(|rule| rule.try_match(ctx))
    }

    /// For diagnostics: which rule would fire and what would it produce?
    pub fn explain(&self, ctx: &GrammarCtx<'_>) -> Vec<RuleExplanation> {
        self.rules
            .iter()
            .map(|rule| RuleExplanation {
                name: rule.name(),
                version: rule.version(),
                matched: rule.try_match(ctx).is_some(),
            })
            .collect()
    }
}

#[derive(Default)]
pub struct RuleSetBuilder {
    rules: Vec<Box<dyn GrammarRule>>,
}

impl RuleSetBuilder {
    pub fn rule(mut self, rule: impl GrammarRule) -> Self {
        self.rules.push(Box::new(rule));
        self
    }

    pub fn build(self) -> RuleSet {
        RuleSet { rules: self.rules }
    }
}
```

---

## MotifQuery — Zero-Cost Query DSL

Instead of duplicating `ctx.motifs.iter().filter(…)` in every rule:

```rust
// ctx.rs

pub struct MotifQuery<'a> {
    inner: &'a [&'a Motif],
}

impl<'a> MotifQuery<'a> {
    pub fn of_kind(self, kind: MotifKind) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(move |m| m.kind == kind)
    }

    pub fn of_kinds(self, kinds: &'static [MotifKind]) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(|m| kinds.contains(&m.kind))
    }

    pub fn value(self) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(|m| classify::is_value(m.kind))
    }

    pub fn approval(self) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(|m| classify::is_approval(m.kind))
    }

    pub fn with_actor(self, actor: Option<Address>) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(move |m| same_actor_opt(m.actor, actor))
    }

    pub fn exclude_ids(self, ids: &'a [MotifId]) -> impl Iterator<Item = &'a Motif> + 'a {
        self.inner.iter().copied().filter(|m| !ids.contains(&m.id))
    }
}
```

`GrammarCtx` grows a single `.query()` entry point:

```rust
impl GrammarCtx<'_> {
    pub fn query(&self) -> MotifQuery<'_> {
        MotifQuery { inner: &self.motifs }
    }
}
```

---

## Example Rule — Before and After

### Before (free function, implicit priority, no name):

```rust
fn rule_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !ctx.approval_motifs().is_empty() { return None; }
    let protocol_swaps = ctx.motifs_of_kind(MotifKind::ProtocolSwap);
    let structural_swaps = ctx.motifs_of_kind(MotifKind::StructuralExchange);
    if protocol_swaps.len() == 1 && structural_swaps.is_empty() && ctx.value_motifs().len() == 1 {
        return Some(ctx.build_intent(IntentKind::Swap, protocol_swaps, Vec::new(), None));
    }
    // …
}
```

### After (named struct, explicit, testable):

```rust
// rules/swap.rs

pub struct PureSwap;

impl GrammarRule for PureSwap {
    fn name(&self) -> &'static str { "pure_swap" }

    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        // No approvals in a pure swap
        if ctx.query().approval().next().is_some() { return None; }

        let values: Vec<_> = ctx.query().value().collect();
        if values.len() != 1 { return None; }

        let motif = values[0];
        if !classify::is_single_swap(motif.kind) { return None; }

        Some(MatchResult::primary(IntentKind::Swap, vec![motif.id]))
    }
}
```

---

## Classification Module (classify.rs)

All `is_*` helpers consolidated in one place, each documented:

```rust
// classify.rs

/// Kinds that represent user-initiated approvals, not economic value flows.
pub fn is_approval(kind: MotifKind) -> bool {
    matches!(kind,
        MotifKind::ApprovalGrant | MotifKind::ApprovalRevoke
        | MotifKind::ApprovalForAllGrant | MotifKind::Permit
    )
}

/// Any motif that is not an approval and not a revert marker.
pub fn is_value(kind: MotifKind) -> bool {
    !is_approval(kind) && kind != MotifKind::TransactionReverted
}

/// Ancillary legs: fee distribution, native wrap/unwrap, routing transfers.
/// These can accompany any dominant DeFi motif without changing the label.
pub fn is_ancillary(kind: MotifKind) -> bool {
    matches!(kind,
        MotifKind::LinearTransfer | MotifKind::IdentityWrap | MotifKind::IdentityUnwrap
    )
}

/// Token exchange across any protocol surface.
pub fn is_exchange(kind: MotifKind) -> bool { … }

/// A single atomic hop (not split/multi-hop).
pub fn is_single_swap(kind: MotifKind) -> bool { … }

/// The dominant DeFi kinds that prevent approval_and_action from firing.
pub fn is_dominant_defi(kind: MotifKind) -> bool { … }
```

---

## Registry — The Only Place Order Lives

```rust
// registry.rs

use crate::l5::rule::{RuleSet, RuleSetBuilder};
use crate::l5::rules::{approval::*, arbitrage::*, control::*, defi::*, nft::*, swap::*, transfer::*};

/// Construct the default ordered rule set for grammar v1.
///
/// Priority: earlier entries shadow later ones.
/// To add a new strategy: implement `GrammarRule`, then insert it at the
/// correct position below—no other file needs to change.
pub fn default_rule_set() -> RuleSet {
    RuleSetBuilder::default()
        // ── Hard stops ──────────────────────────────────────────────────
        .rule(TransactionReverted)
        .rule(MultiUserOperationUnsupported)
        // ── Simple value flows ───────────────────────────────────────────
        .rule(SimpleTransfer)
        // ── Swap family ─────────────────────────────────────────────────
        .rule(SwapWithTransfers)
        .rule(PureSwap)
        .rule(ExchangeRoute)
        .rule(StructuralExchangeOnly)
        // ── Arbitrage family ────────────────────────────────────────────
        .rule(FlashOrCyclicArbitrage)
        .rule(ArbitrageFromConvergenceOrCycle)
        .rule(ArbitrageFromCycleAndRoute)
        // ── Aggregated swap ──────────────────────────────────────────────
        .rule(AggregatedSwapOrArbitrage)
        .rule(AggregatedSwapWithTransfers)
        .rule(AggregatedSwap)
        // ── Cyclic exchange ─────────────────────────────────────────────
        .rule(CyclicExchange)
        // ── Liquidation ─────────────────────────────────────────────────
        .rule(LiquidationWithSwap)
        // ── Leveraged positions ─────────────────────────────────────────
        .rule(LeveragedPositionOpen)
        .rule(LeveragedPositionClose)
        // ── DeFi single-motif + transfers ───────────────────────────────
        .rule(LendingDepositWithTransfers)
        .rule(RepayWithTransfers)
        .rule(LoanRefinancedWithTransfers)
        .rule(LiquidityProvisionWithTransfers)
        .rule(LiquidityRemovalWithTransfers)
        .rule(LiquidityRemovalWithExchange)
        .rule(BridgeDepositWithTransfers)
        // ── Single-motif fallbacks (generated via macro) ─────────────────
        .rule(SingleMotif::new(MotifKind::LiquidityAdd,          IntentKind::LiquidityProvision))
        .rule(SingleMotif::new(MotifKind::LiquidityRemove,       IntentKind::LiquidityRemoval))
        .rule(SingleMotif::new(MotifKind::LendingDeposit,        IntentKind::LendingDeposit))
        .rule(SingleMotif::new(MotifKind::LendingWithdraw,       IntentKind::LendingWithdraw))
        .rule(SingleMotif::new(MotifKind::LoanRefinanced,        IntentKind::LoanRefinanced))
        .rule(SingleMotif::new(MotifKind::Borrow,                IntentKind::Borrow))
        .rule(SingleMotif::new(MotifKind::Repay,                 IntentKind::Repay))
        .rule(SingleMotif::new(MotifKind::Liquidate,             IntentKind::Liquidation))
        .rule(SingleMotif::new(MotifKind::BridgeDepositLocal,    IntentKind::BridgeOutLocal))
        .rule(SingleMotif::new(MotifKind::BridgeWithdrawLocal,   IntentKind::BridgeInLocal))
        .rule(SingleMotif::new(MotifKind::NftSale,               IntentKind::NftSale))
        .rule(SingleMotif::new(MotifKind::NftPaymentCandidate,   IntentKind::NftPurchase))
        // ── Wrap / unwrap ────────────────────────────────────────────────
        .rule(UnwrapWithTransfers)
        .rule(NativeUnwrapOnly)
        .rule(NativeWrapOnly)
        // ── Approvals ───────────────────────────────────────────────────
        .rule(ApprovalOnly)
        .rule(ApprovalAndAction)
        // ── Batch ───────────────────────────────────────────────────────
        .rule(BatchTransfer)
        .rule(Batch)
        // ── Non-economic ────────────────────────────────────────────────
        .rule(NonEconomic)
        .build()
}
```

The fallback `UnknownComplexFlow` is handled in `mod.rs` via `evaluate().unwrap_or_else(…)`.

---

## SingleMotif — Eliminating the Boilerplate

The 10+ nearly-identical `rule_single_value_motif` calls become a generic rule:

```rust
// rules/control.rs

pub struct SingleMotif {
    motif_kind: MotifKind,
    intent_kind: IntentKind,
}

impl SingleMotif {
    pub const fn new(motif_kind: MotifKind, intent_kind: IntentKind) -> Self {
        Self { motif_kind, intent_kind }
    }
}

impl GrammarRule for SingleMotif {
    fn name(&self) -> &'static str { "single_motif" }

    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        let motifs: Vec<_> = ctx.query().of_kind(self.motif_kind).collect();
        let values: Vec<_> = ctx.query().value().collect();
        if motifs.len() == 1 && values.len() == 1 {
            Some(MatchResult::primary(self.intent_kind, vec![motifs[0].id]))
        } else {
            None
        }
    }
}
```

---

## Fragment-First Composition (mod.rs / graph.rs)

The v2 graph replaces the special-cased `arbitrage_fragments` with a general
mechanism: every `MatchResult` can carry `extra_fragments`.

```rust
// mod.rs

pub fn compose_intent_composition(
    l4: &L4Meaning,
    attribution: &AttributionContext,
    evidence: &Evidence,
    classifier_version: u32,
) -> IntentComposition {
    let ctx = GrammarCtx::new(&l4.motifs, &l4.semantic_scopes, attribution, classifier_version);

    let rule_set = registry::default_rule_set(); // cached via OnceLock in practice

    let result = rule_set
        .evaluate(&ctx)
        .unwrap_or_else(|| MatchResult::unknown_complex(&ctx));

    let fragments = build_fragments(&result, &ctx);
    let projected_intent = build_projected_intent(&result, &ctx, classifier_version);

    IntentComposition {
        id: 0,
        fragments,
        projected_intent,
        provenance: IntentProvenance {
            grammar_version: GRAMMAR_VERSION,
            classifier_version,
        },
    }
}
```

---

## Caching the RuleSet

Rule structs carry no state. Allocate once at startup:

```rust
// registry.rs

use std::sync::OnceLock;

static DEFAULT_RULE_SET: OnceLock<RuleSet> = OnceLock::new();

pub fn get_default_rule_set() -> &'static RuleSet {
    DEFAULT_RULE_SET.get_or_init(default_rule_set)
}
```

---

## Future Extension Points

| Scenario | What to do |
|---|---|
| New DeFi primitive (e.g. perps) | Add `PerpPositionOpen` struct in `rules/defi.rs`, register in `registry.rs` |
| Chain-specific rule override | Construct a chain-specific `RuleSet` via `RuleSetBuilder` seeded from defaults |
| Rule A/B testing | Accept `RuleSet` as a parameter in `compose_intent_composition` |
| Weighted confidence | Add `fn confidence_weight(&self) -> f32` to the trait with a default impl |
| Multi-fragment batches | Rules return `extra_fragments`; the fragment builder already handles them |
| Rule observability | `rule_set.explain(ctx)` returns the full rule trace for any transaction |
| Disabling a rule in tests | Build a custom `RuleSet` that omits the rule under test |
| Protocol-specific sub-grammars | Nest a `RuleSet` inside a rule for protocol-scoped matching |

---

## How to Add a New L5 Rule

The implemented architecture keeps evaluation deterministic and makes the insertion point explicit:

1. Add or update the rule in the relevant domain module under `src/l5_composition/rules/` (`defi.rs`, `transfer.rs`, `bridge.rs`, `nft.rs`, `control.rs`, or `utility.rs`).
2. Register it in `src/l5_composition/registry.rs` at the exact priority slot where it should run. Earlier rules win.
3. Add tests in `tests/l5_composition.rs` that assert the emitted `IntentKind`, primary/secondary motifs, and, when order matters, the matched rule name via `explain_rules`.

Rules should return a `MatchResult` through the rule engine. If the intent needs richer v2 composition, attach `extra_fragments` from the rule rather than adding a special case in `graph.rs`.

The public diagnostics helpers are:

```rust
use paralens::l5_composition::{default_rule_names, explain_rules};
```

Use `default_rule_names()` for priority regression tests, and `explain_rules(...)` when debugging why a transaction matched a particular rule.

---

## What to Clean Up in the Current Code

| Issue | Fix |
|---|---|
| `dbg!(&primary)` in `rule_arbitrage_from_cycle_and_route` | Removed |
| Commented-out block in `rule_liquidity_removal_with_transfers` | Removed |
| Duplicate `rule_single_value_motif(NftSale, …)` call | Removed by the `SingleMotifRule` registry entry |
| `let _ = sales_actor` in `rule_nft_sale_with_transfers` | Removed |
| `GRAMMAR_VERSION` and `GRAPH_VERSION` are different values in the same binary | Unified under `GRAMMAR_VERSION` |

---

## Migration Path

1. Extract `classify.rs` from the existing helper functions — zero behaviour change.
2. Introduce `GrammarRule` trait and `RuleSet` — still backed by the existing free functions internally.
3. Port each free function to a named struct one at a time, running existing tests after each.
4. Replace `compose_primary_intent`'s `.or_else()` chain with `rule_set.evaluate(ctx)`.
5. Retire `graph.rs`'s special-cased `arbitrage_fragments`; express it as `extra_fragments` on the arbitrage rules.
6. Delete the free functions.
