//! Deterministic ordered L5 grammar.
//!
//! Rules in this module are evaluated in a fixed priority order. The first
//! matching rule emits the transaction intent; later rules are not considered.
//! All motif iteration is sorted by `(scope_id, id)` before matching.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::LaneId;
use crate::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use crate::l4_meaning::{Motif, MotifKind, MotifStatus, SemanticScope, SemanticScopeKind};

use super::classify::{
    is_ancillary_value_kind, is_cycle_envelope_kind, is_dominant_defi_value_kind, is_exchange_kind,
    is_exchange_or_arbitrage_kind, is_single_defi_envelope, is_single_swap_kind,
};
use super::ctx::GrammarCtx;
use super::intent::{Intent, IntentKind, IntentStatus};
use super::registry::get_default_rule_set;

/// Compose the primary transaction-level intent with the L5 v1 grammar.
#[must_use]
pub fn compose_primary_intent(
    motifs: &[Motif],
    semantic_scopes: &BTreeMap<ScopeId, Vec<SemanticScope>>,
    evidence: &Evidence,
    attribution: &AttributionContext,
    classifier_version: u32,
) -> Intent {
    let ctx = GrammarCtx::new(
        motifs,
        semantic_scopes,
        attribution,
        classifier_version,
        None,
        false,
        0,
        None,
        false,
        0,
        false,
    );
    if evidence.tx.to.is_none() && ctx.motifs.is_empty() {
        return ctx.build_empty_value_intent(IntentKind::ContractDeployment);
    }
    get_default_rule_set()
        .evaluate(&ctx)
        .map(|matched| matched.intent)
        .unwrap_or_else(|| rule_unknown_complex_flow(&ctx))
}

pub(crate) fn rule_non_economic(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    ctx.motifs
        .is_empty()
        .then(|| ctx.build_empty_value_intent(IntentKind::NonEconomic))
}

/// The transaction's primary effect is deploying contract(s) — factory/pair/token
/// creation or an attacker's helper-contract deploy — surfaced from CREATE/CREATE2
/// frames even when `tx.to` is set (so it is not a raw top-level deploy). Registered
/// as a bottom fallback: it only fires when no value-bearing motif formed, so it can
/// only upgrade what would otherwise be `NonEconomic`. Actor is the signer.
pub(crate) fn rule_contract_deployment(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if ctx.deployed_contract_count == 0 || !ctx.value_motifs().is_empty() {
        return None;
    }
    let mut intent = ctx.build_empty_value_intent(IntentKind::ContractDeployment);
    intent.actor = Some(ctx.attribution.tx_signer);
    Some(intent)
}

/// The signer called a contract that drove activity across multiple venues/pools but
/// received only (no real outflow) and produced no classifiable value outcome — a
/// probe/seed/harvest with dust net, the multi-pool-interaction signature of an
/// attacker/MEV setup (see `dust_multipool_interaction`). Registered as a bottom
/// fallback above `non_economic`: it only fires when the motifs are empty or just a
/// single `ClosedValueFlow` shadow of the churn, so it upgrades exactly what would
/// otherwise be `NonEconomic` / `UnknownComplexFlow`. Actor is the signer.
pub(crate) fn rule_contract_interaction(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !ctx.dust_multipool_interaction {
        return None;
    }
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| motif.kind != MotifKind::ClosedValueFlow)
    {
        return None;
    }
    let primary = ctx.value_motifs();
    let mut intent = ctx.build_intent(
        IntentKind::ContractInteraction,
        primary,
        Vec::new(),
        Some(IntentStatus::Proven),
    );
    intent.actor = Some(ctx.attribution.tx_signer);
    Some(intent)
}

pub(crate) fn rule_transaction_reverted(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let reverted = ctx.motifs_of_kind(MotifKind::TransactionReverted);
    if reverted.is_empty() {
        return None;
    }
    Some(ctx.build_intent(
        IntentKind::TransactionReverted,
        reverted,
        Vec::new(),
        Some(IntentStatus::Proven),
    ))
}

pub(crate) fn rule_multi_user_operation_unsupported(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let semantic_unsupported = ctx
        .semantic_scopes
        .values()
        .flatten()
        .any(|scope| matches!(scope.kind, SemanticScopeKind::MultiUserOperationUnsupported));
    if ctx.attribution.authority_status != AuthorityStatus::MultipleUserOperationsUnsupported
        && !semantic_unsupported
    {
        return None;
    }

    Some(ctx.build_intent(
        IntentKind::Batch,
        ctx.value_motifs(),
        ctx.approval_motifs(),
        Some(IntentStatus::Unsupported),
    ))
}

pub(crate) fn rule_approval_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let approvals = ctx.approval_motifs();
    if approvals.is_empty() || !ctx.value_motifs().is_empty() {
        return None;
    }
    Some(ctx.build_intent(IntentKind::ApprovalOnly, approvals, Vec::new(), None))
}

pub(crate) fn rule_approval_and_action(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let approvals = ctx.approval_motifs();
    let values = ctx.value_motifs();
    if approvals.is_empty() || values.is_empty() {
        return None;
    }
    // Swap / LP / lending envelopes are classified by earlier compound rules even with approvals.
    if values
        .iter()
        .any(|motif| is_dominant_defi_value_kind(motif.kind))
    {
        return None;
    }
    Some(ctx.build_intent(IntentKind::ApprovalAndAction, values, approvals, None))
}

pub(crate) fn rule_native_wrap_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let wraps = ctx.motifs_of_kind(MotifKind::IdentityWrap);
    if wraps.len() == 1 && ctx.other_value_motifs(MotifKind::IdentityWrap).is_empty() {
        return Some(ctx.build_intent(IntentKind::NativeWrapOnly, wraps, Vec::new(), None));
    }
    None
}

pub(crate) fn rule_native_unwrap_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let unwraps = ctx.motifs_of_kind(MotifKind::IdentityUnwrap);
    if unwraps.len() == 1 && ctx.other_value_motifs(MotifKind::IdentityUnwrap).is_empty() {
        return Some(ctx.build_intent(IntentKind::NativeUnwrapOnly, unwraps, Vec::new(), None));
    }
    None
}

pub(crate) fn rule_unwrap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let unwrap = ctx
        .motifs_of_kind(MotifKind::IdentityUnwrap)
        .into_iter()
        .next()?;
    let transfers: Vec<_> = ctx.motifs_of_kind(MotifKind::LinearTransfer);

    if transfers.is_empty() {
        return None;
    }

    let mut primary = vec![unwrap];
    primary.extend(transfers);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();

    Some(ctx.build_intent(IntentKind::NativeUnwrapOnly, primary, secondary, None))
}
pub(crate) fn rule_simple_transfer(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let transfers = ctx.motifs_of_kind(MotifKind::LinearTransfer);
    if transfers.len() == 1 && ctx.other_value_motifs(MotifKind::LinearTransfer).is_empty() {
        return Some(ctx.build_intent(IntentKind::SimpleTransfer, transfers, Vec::new(), None));
    }
    None
}

pub(crate) fn rule_batch_transfer(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let transfers = ctx.motifs_of_kind(MotifKind::LinearTransfer);
    if transfers.len() >= 2 && ctx.other_value_motifs(MotifKind::LinearTransfer).is_empty() {
        return Some(ctx.build_intent(IntentKind::BatchTransfer, transfers, Vec::new(), None));
    }
    None
}

/// An NFT acquisition: the authority (the EOA) received an NFT (ERC-721/1155) in
/// this transaction against a payment. L3/L4 often resolve this only as transfers
/// or a generic exchange (the NFT mint-from-null or marketplace settlement is not a
/// recognised position), so a Swap / SimpleTransfer / Batch label understates it.
/// Promote to `NftPurchase`. Gated so a recognised protocol action that merely mints
/// a position NFT (a Uniswap V4 LP, a lending receipt, a marketplace `NftSale`)
/// keeps its own stronger label.
pub(crate) fn rule_nft_acquisition(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !ctx.authority_acquired_nft {
        return None;
    }
    let has_protocol_position = ctx.motifs.iter().any(|motif| {
        matches!(
            motif.kind,
            MotifKind::LiquidityAdd
                | MotifKind::LiquidityRemove
                | MotifKind::LendingDeposit
                | MotifKind::LendingWithdraw
                | MotifKind::Borrow
                | MotifKind::Repay
                | MotifKind::Liquidate
                | MotifKind::BridgeDepositLocal
                | MotifKind::BridgeWithdrawLocal
                | MotifKind::FlashLoan
                | MotifKind::LoanRefinanced
                | MotifKind::NftSale
        )
    });
    if has_protocol_position {
        return None;
    }
    let primary = ctx.value_motifs();
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::NftPurchase, primary, secondary, None))
}

/// A closed value system whose actor only *sends* (no inbound legs) is a plain
/// disbursement of one asset — a transfer out, possibly split across recipients or
/// skimming a protocol fee, or a bare deposit to a contract — not an unresolved
/// complex flow. Reclassify a lone such `ClosedValueFlow` as a `SimpleTransfer`
/// rather than letting it fall through to `UnknownComplexFlow`. A two-sided closed
/// system (the actor also receives an asset — a swap/acquisition shape) keeps
/// non-empty `input_edges` and is left untouched.
pub(crate) fn rule_closed_outflow_transfer(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let values = ctx.value_motifs();
    let [flow] = values.as_slice() else {
        return None;
    };
    // `input_edges` = value the actor puts *into* the system (sends); `output_edges`
    // = value it receives back. A pure outflow has the actor only sending, so
    // `output_edges` is empty while `input_edges` is not.
    if flow.kind != MotifKind::ClosedValueFlow
        || !flow.output_edges.is_empty()
        || flow.input_edges.is_empty()
    {
        return None;
    }
    Some(ctx.build_intent(
        IntentKind::SimpleTransfer,
        vec![flow],
        ctx.approval_motifs(),
        None,
    ))
}

/// True when a Proven debt action (an Aave-style `Repay` or `Borrow`) is present.
/// The accompanying swap/exchange legs are then mechanics of that debt action — a
/// repay-with-collateral (flash-borrow, swap collateral to the debt asset, repay) or
/// a leverage open — so the generic swap rules defer to the dedicated repay/borrow
/// rules rather than understating the transaction as a plain swap.
fn defers_to_debt_action(ctx: &GrammarCtx<'_>) -> bool {
    [MotifKind::Repay, MotifKind::Borrow]
        .into_iter()
        .any(|kind| {
            ctx.motifs_of_kind(kind)
                .iter()
                .any(|motif| motif.status == MotifStatus::Proven)
        })
}

pub(crate) fn rule_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // Defer a profit-only operating-contract arbitrage to its dedicated rule
    // (which out-ranks AggregatedSwap but is ordered after the swap rules).
    if is_operating_contract_profit_arbitrage(ctx) || defers_to_debt_action(ctx) {
        return None;
    }
    if !ctx.approval_motifs().is_empty() {
        return None;
    }
    let protocol_swaps = ctx.motifs_of_kind(MotifKind::ProtocolSwap);
    let structural_swaps = ctx.motifs_of_kind(MotifKind::StructuralExchange);
    if protocol_swaps.len() == 1 && structural_swaps.is_empty() && ctx.value_motifs().len() == 1 {
        return Some(ctx.build_intent(IntentKind::Swap, protocol_swaps, Vec::new(), None));
    }
    if structural_swaps.len() == 1 && protocol_swaps.is_empty() && ctx.value_motifs().len() == 1 {
        return Some(ctx.build_intent(IntentKind::Swap, structural_swaps, Vec::new(), None));
    }
    None
}
pub(crate) fn rule_swap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // Defer a profit-only operating-contract arbitrage to its dedicated rule
    // (which out-ranks AggregatedSwap but is ordered after the swap rules).
    if is_operating_contract_profit_arbitrage(ctx) || defers_to_debt_action(ctx) {
        return None;
    }
    let swaps: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| is_single_swap_kind(motif.kind))
        .collect();
    if swaps.len() != 1 {
        return None;
    }
    let swap = swaps[0];
    // The swap's ancillary legs — fee/wrap transfers and the single-lane
    // `ClosedValueFlow` shadow of an MEV builder tip (an ETH `coinbase`/tip leg an
    // MEV bot bundles with its swap) — are absorbed. Any *other* value action blocks
    // the pure-swap classification.
    if ctx.value_motifs().iter().any(|motif| {
        motif.id != swap.id
            && !is_ancillary_value_kind(motif.kind)
            && motif.kind != MotifKind::ClosedValueFlow
    }) {
        return None;
    }

    let ancillaries: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| motif.id != swap.id)
        .collect();

    let mut primary = vec![swap];
    primary.extend(ancillaries);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Swap, primary, secondary, None))
}

pub(crate) fn rule_bridge_deposit_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let deposits = ctx.motifs_of_kind(MotifKind::BridgeDepositLocal);
    if deposits.len() != 1 {
        return None;
    }
    let deposit = deposits[0];
    // A bridge deposit's value legs frequently land in a single-lane
    // `AmbiguousClosedSystem` → `ClosedValueFlow` (the asset routed through the
    // bridge/aggregator to the spoke pool). That is the bridge's own mechanics, not
    // a competing action — the named `BridgeDepositLocal` event explains it. Treat
    // it as ancillary (it goes to `secondary`); only a genuinely different value
    // action (e.g. a swap exchange leg) blocks the pure-bridge classification.
    if ctx.value_motifs().iter().any(|motif| {
        motif.id != deposit.id
            && !is_ancillary_value_kind(motif.kind)
            && motif.kind != MotifKind::ClosedValueFlow
    }) {
        return None;
    }
    let primary = vec![deposit];
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::BridgeDeposit, primary, secondary, None))
}

pub(crate) fn rule_aggregated_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if defers_to_debt_action(ctx) {
        return None;
    }
    for kind in [
        MotifKind::ProtocolSplitSwap,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralSplitExchange,
        MotifKind::StructuralMultiHopExchange,
    ] {
        let motifs = ctx.motifs_of_kind(kind);
        if motifs.len() == 1 && ctx.value_motifs().len() == 1 {
            return Some(ctx.build_intent(IntentKind::AggregatedSwap, motifs, Vec::new(), None));
        }
    }
    None
}
pub(crate) fn rule_aggregated_swap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if defers_to_debt_action(ctx) {
        return None;
    }
    let exchanges: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| is_exchange_kind(motif.kind))
        .collect();
    if exchanges.len() < 2 {
        return None;
    }
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| is_cycle_envelope_kind(motif.kind))
    {
        return None;
    }
    if has_flash_loan_semantic_scope(ctx) {
        return None;
    }
    let exchange_ids: std::collections::BTreeSet<_> = exchanges.iter().map(|m| m.id).collect();

    // Collect ancillary motifs (wraps, transfers) as primary alongside exchanges.
    // Other non-exchange, non-ancillary value motifs (ClosedValueFlow, etc.) become secondary.
    let ancillaries: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| !exchange_ids.contains(&motif.id) && is_ancillary_value_kind(motif.kind))
        .collect();

    let mut primary = exchanges;
    primary.extend(ancillaries);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();

    Some(ctx.build_intent(IntentKind::AggregatedSwap, primary, secondary, None))
}
pub(crate) fn rule_exchange_route(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if defers_to_debt_action(ctx) {
        return None;
    }
    let values = ctx.value_motifs();
    if values.len() < 2 || !values.iter().all(|motif| is_exchange_kind(motif.kind)) {
        return None;
    }
    let first_actor = values.iter().find_map(|motif| motif.actor);
    if first_actor.is_some()
        && values
            .iter()
            .any(|motif| motif.actor.is_some() && motif.actor != first_actor)
    {
        return None;
    }
    Some(ctx.build_intent(
        IntentKind::AggregatedSwap,
        values,
        ctx.approval_motifs(),
        None,
    ))
}

pub(crate) fn rule_structural_exchange_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if defers_to_debt_action(ctx) {
        return None;
    }
    let exchanges = ctx.motifs_of_kind(MotifKind::StructuralExchange);
    if exchanges.len() == 1 && ctx.value_motifs().len() == 1 {
        return Some(ctx.build_intent(
            IntentKind::StructuralExchangeOnly,
            exchanges,
            Vec::new(),
            None,
        ));
    }
    None
}

pub(crate) fn rule_aggregated_swap_or_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if defers_to_debt_action(ctx) {
        return None;
    }
    let primary: Vec<_> = [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralSplitExchange,
    ]
    .into_iter()
    .flat_map(|kind| ctx.motifs_of_kind(kind))
    .collect();
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::AggregatedSwap, primary, secondary, None))
}

pub(crate) fn rule_arbitrage_from_convergence_or_cycle(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let convergence = ctx
        .motifs_of_kind(MotifKind::CrossPoolPriceConvergence)
        .into_iter()
        .next()?;

    let primary = vec![convergence];
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Arbitrage, primary, secondary, None))
}

/// A flash loan / borrow-repay envelope (`StructuralRoundTrip`) or a registry flash
/// scope is arbitrage evidence **unless** the transaction also carries a recognized
/// lending/position action. A flash loan combined with a repay / withdraw / deposit /
/// borrow / liquidity / liquidation is flash-*assisted* DeFi — repay-with-collateral,
/// a collateral swap, deleveraging, self-liquidation — where the round trip is the
/// loan being repaid, not value being extracted. A flash loan with only swap/exchange
/// legs (and no lending action) is a genuine flash arbitrage.
fn flash_envelope_is_arbitrage(ctx: &GrammarCtx<'_>) -> bool {
    !ctx.motifs.iter().any(|motif| {
        matches!(
            motif.kind,
            MotifKind::Repay
                | MotifKind::LendingWithdraw
                | MotifKind::LendingDeposit
                | MotifKind::Borrow
                | MotifKind::LiquidityAdd
                | MotifKind::LiquidityRemove
                | MotifKind::Liquidate
                | MotifKind::LoanRefinanced
        )
    })
}

pub(crate) fn rule_arbitrage_from_cycle_and_route(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // `CyclicExchange`/`CyclicArbitrage` are exchange cycles; a `StructuralRoundTrip`
    // is a flash borrow/repay envelope, which is arbitrage evidence only when the
    // actor ends profit-only (otherwise it is a flash-assisted repay/leverage op).
    let has_cycle = !ctx.motifs_of_kind(MotifKind::CyclicExchange).is_empty()
        || !ctx.motifs_of_kind(MotifKind::CyclicArbitrage).is_empty()
        || (!ctx
            .motifs_of_kind(MotifKind::StructuralRoundTrip)
            .is_empty()
            && flash_envelope_is_arbitrage(ctx));
    if !has_cycle {
        return None;
    }

    let mut primary = Vec::new();
    for kind in [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::CyclicArbitrage,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralSplitExchange,
        MotifKind::ProtocolSwap,
        MotifKind::StructuralExchange,
    ] {
        primary.extend(ctx.motifs_of_kind(kind));
    }
    if primary.is_empty() {
        return None;
    }

    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Arbitrage, primary, secondary, None))
}

pub(crate) fn rule_cyclic_exchange(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let cycles = ctx.motifs_of_kind(MotifKind::CyclicExchange);
    if cycles.is_empty() {
        return None;
    }
    let cycle_ids: Vec<_> = cycles.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !cycle_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::CyclicExchange, cycles, secondary, None))
}

pub(crate) fn rule_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let flash_loans = ctx.motifs_of_kind(MotifKind::FlashLoan);
    let cyclic_arbs = ctx.motifs_of_kind(MotifKind::CyclicArbitrage);
    let has_flash_scope = has_flash_loan_semantic_scope(ctx);
    // A flash loan implies arbitrage only when the actor ends profit-only — flash
    // loans equally serve repay-with-collateral, collateral swaps and deleveraging.
    let primary = if !flash_loans.is_empty() && flash_envelope_is_arbitrage(ctx) {
        vec![flash_loans[0]]
    } else if !cyclic_arbs.is_empty() && has_arbitrage_route_evidence(ctx) {
        vec![cyclic_arbs[0]]
    } else if has_flash_scope
        && has_arbitrage_route_evidence(ctx)
        && flash_envelope_is_arbitrage(ctx)
    {
        arbitrage_route_motifs(ctx)
    } else {
        return None;
    };
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Arbitrage, primary, secondary, None))
}

/// Operating-contract profit-only arbitrage.
///
/// An MEV-bot / private settlement contract (`operating_subject`) that ends the
/// transaction with a **profit-only** net position — at least one asset gained
/// and *no* net outflow in any asset — has extracted value without committing
/// capital. That is the defining signature of arbitrage and is structurally
/// impossible for a genuine swap (a swap always shows a negative delta for the
/// asset the user sold). When such an actor also carries real exchange / route
/// structure, classify as `Arbitrage` rather than letting it fall through to
/// `AggregatedSwap`.
///
/// This catches multi-leg / flash-funded arbitrage whose closed cycle is
/// fragmented across many L3 primitives (so no single route upgrades to a
/// `ProfitableClosedCycle`), and whose Uniswap V3 flash *swaps* emit no flash
/// event (so the registry flash path never fires). It is deliberately gated to
/// the operating contract: ordinary user swaps route via public infrastructure
/// with no operating contract elected, so they can never reach this rule.
pub(crate) fn rule_operating_contract_profit_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !is_operating_contract_profit_arbitrage(ctx) {
        return None;
    }
    // Prefer the decoded exchange/route motifs as primary evidence. When the
    // trade structure was not decoded into exchange motifs (the swap-event
    // fallback path), attach the actor's value legs so the intent is not empty.
    let mut primary = arbitrage_route_motifs(ctx);
    if primary.is_empty() {
        primary = ctx.value_motifs();
    }
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Arbitrage, primary, secondary, None))
}

/// Predicate for the operating-contract profit-only arbitrage shape. True when
/// **all** hold: (1) an operating contract is elected; (2) its whole-tx net
/// position is profit-only (gained value with no net outflow); (3) real exchange
/// / multi-hop structure is present (excludes pure reward claims / sweeps).
///
/// Also consulted by the swap rules so they decline this shape and let it fall
/// through to `rule_operating_contract_profit_arbitrage` — otherwise a circular
/// arbitrage fragmented into one exchange leg + transfers would be grabbed as a
/// plain `Swap` first (those rules out-rank the arbitrage rule).
pub(crate) fn is_operating_contract_profit_arbitrage(ctx: &GrammarCtx<'_>) -> bool {
    // Gate 1: contract-operated transaction only (MEV bot / private settlement).
    if ctx.attribution.operating_subject.is_none() {
        return false;
    }
    // Gate 2: the operating contract's whole-tx net position is profit-only.
    let Some(deltas) = ctx.operating_subject_deltas.as_ref() else {
        return false;
    };
    if !actor_net_is_profit_only(deltas) {
        return false;
    }
    // Gate 3: real trading structure is present — either decoded exchange/route
    // motifs, or (fallback) a registry-recognised `Swap` event occurred. The
    // fallback covers venues whose swap cycle L3 could not assemble into an
    // exchange motif (e.g. a Bancor native-ETH flash arb that lands in a
    // Residual scope); a profit-only operating contract that traded is an
    // arbitrage, not a sweep. Reward claims / sweeps emit no swap event.
    !arbitrage_route_motifs(ctx).is_empty() || ctx.has_registry_swap_event
}

/// True when the actor gained value in at least one lane and has **no** net
/// outflow in any lane. In an arbitrage the intermediate assets net to exactly
/// zero by conservation and the profit lane(s) are strictly positive; a genuine
/// swap always has a strictly-negative lane (the sold asset) and so fails here.
/// Strict (no dust tolerance) by design — it only ever *adds* an `Arbitrage`
/// classification when the profit-only shape is unambiguous, erring toward
/// leaving the existing label untouched.
fn actor_net_is_profit_only(deltas: &BTreeMap<LaneId, I256>) -> bool {
    let mut has_positive = false;
    for delta in deltas.values() {
        if delta.is_negative() {
            return false;
        }
        if delta.is_positive() {
            has_positive = true;
        }
    }
    has_positive
}

/// True when the actor both **sold** value (≥1 strictly-negative lane) and
/// **bought** value (≥1 strictly-positive lane) on net — the signature of a token
/// exchange. This is the structural opposite of [`actor_net_is_profit_only`] (a
/// swap always has a negative lane; an arbitrage never does), so the routed-swap
/// rule and the profit-arbitrage rule can never both fire.
fn actor_net_is_bilateral_exchange(deltas: &BTreeMap<LaneId, I256>) -> bool {
    let has_positive = deltas.values().any(I256::is_positive);
    let has_negative = deltas.values().any(I256::is_negative);
    has_positive && has_negative
}

/// A routed token swap executed by an operating contract through a venue whose
/// legs L3 could not assemble into an exchange motif — e.g. a swap routed through
/// 1:1 wrapper tokens (Ring Protocol "Few Wrapped"), where the wrapper
/// mint-from-null / burn-to-null edges sever the actor's in-leg from its out-leg
/// and the recognised pool `Swap` event has no exchange motif to upgrade. Such a
/// transaction otherwise falls through to `BatchTransfer` / `ApprovalAndAction`.
///
/// Gates (mirror [`is_operating_contract_profit_arbitrage`]):
/// 1. an operating contract is elected (MEV bot / executor / smart wallet);
/// 2. its whole-tx net position is a **bilateral exchange** (sold and bought);
/// 3. a registry `Swap` event actually fired — proof a swap happened, and the
///    discriminator from a genuine multi-asset batch send / sweep (no swap event);
/// 4. no exchange/route motif was decoded (the disconnected fallback case;
///    redundant with the late rule ordering but explicit and safe).
pub(crate) fn is_operating_contract_routed_swap(ctx: &GrammarCtx<'_>) -> bool {
    if ctx.attribution.operating_subject.is_none() {
        return false;
    }
    let Some(deltas) = ctx.operating_subject_deltas.as_ref() else {
        return false;
    };
    if !actor_net_is_bilateral_exchange(deltas) {
        return false;
    }
    if !ctx.has_registry_swap_event {
        return false;
    }
    arbitrage_route_motifs(ctx).is_empty()
}

/// Fallback rule: an operating contract's routed swap that L3 could not assemble
/// into an exchange motif (see [`is_operating_contract_routed_swap`]). Emits
/// `AggregatedSwap` from the actor's transfer legs rather than letting it degrade
/// to `BatchTransfer` / `ApprovalAndAction`. Status is `PartiallyProven` (Medium):
/// the swap is inferred from the actor's net position plus a registry swap event,
/// not from a structurally-closed exchange.
pub(crate) fn rule_operating_contract_aggregated_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !is_operating_contract_routed_swap(ctx) {
        return None;
    }
    let primary = ctx.value_motifs();
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(
        IntentKind::AggregatedSwap,
        primary,
        secondary,
        Some(IntentStatus::PartiallyProven),
    ))
}

/// A routed token swap executed *through a registered infrastructure venue* (a
/// public router / aggregator) whose legs L3 could not assemble into an exchange
/// motif because the swap **output was delivered to a different address than the
/// payer** (a swap with an external `recipient`/`receiver`: a sponsored/gasless
/// swap, a "buy and send to another wallet", or MEV inventory funding). The payer
/// and the beneficiary are different nodes, so no node both pays the input and
/// receives the output, no exchange leg forms, and the recognised pool `Swap`
/// event has no motif to upgrade — the transaction otherwise degrades to
/// `BatchTransfer`.
///
/// This is the bare-EOA counterpart to [`is_operating_contract_routed_swap`]
/// (which handles the operating-contract case): here there is **no** operating
/// subject and the actor's net is a one-sided outflow (the bought asset left to the
/// third party), so neither the operating-subject gate nor a bilateral-net gate can
/// fire. Gates:
/// 1. no operating contract is elected (`tx.to` is the infrastructure router);
/// 2. `tx.to` is infrastructure — the swap was *routed* through a registered venue,
///    which a genuine multisend (whose `tx.to` is an unregistered contract) is not;
/// 3. a registry `Swap` event fired — proof a swap happened, the discriminator from
///    a genuine batch send / payroll / airdrop (no swap event);
/// 4. every value motif is pure swap **mechanics** — a transfer leg or the native
///    wrap/unwrap of the input/output ([`is_swap_mechanics_kind`]) — with at least
///    one transfer leg (the one that delivered the output to the external
///    recipient). This implies no exchange/lending/NFT/bridge/LP motif formed, and
///    that the output never returned to the actor (a returning output would have
///    formed an exchange motif). It catches both decompositions seen in the wild:
///    all-`LinearTransfer` legs, and a `LinearTransfer` output leg plus an
///    `IdentityWrap` of the input ETH (e.g. the SushiSwap router path).
fn is_infrastructure_routed_swap(ctx: &GrammarCtx<'_>) -> bool {
    if ctx.attribution.operating_subject.is_some() {
        return false;
    }
    if !ctx.attribution.tx_to_is_infrastructure {
        return false;
    }
    if ctx.registry_swap_event_count == 0 {
        return false;
    }
    let value_motifs = ctx.value_motifs();
    let has_transfer_leg = value_motifs
        .iter()
        .any(|motif| motif.kind == MotifKind::LinearTransfer);
    has_transfer_leg
        && value_motifs
            .iter()
            .all(|motif| is_swap_mechanics_kind(motif.kind))
}

/// Motif kinds that are pure mechanics of a routed swap: the transfer legs, the
/// native-token wrap/unwrap of the input/output, and the single-lane `ClosedValueFlow`
/// shadow a conduit-routed swap leaves when L3 reads its WETH pass-through as a closed
/// system. A swap whose legs shattered (e.g. the output was delivered to an external
/// recipient, or it was split across pools through a zero-net conduit, so no exchange
/// motif formed) decomposes into only these. Deliberately excludes every *named*
/// protocol motif (exchange/lending/NFT/bridge/LP), so the presence of any of those
/// makes [`is_infrastructure_routed_swap`] decline.
fn is_swap_mechanics_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::LinearTransfer
            | MotifKind::IdentityWrap
            | MotifKind::IdentityUnwrap
            | MotifKind::ClosedValueFlow
    )
}

/// Fallback rule: a swap routed through a registered router/aggregator whose output
/// went to an external recipient, so L3 could not assemble it into an exchange motif
/// (see [`is_infrastructure_routed_swap`]). Emits `Swap` for a single-hop route
/// (one `Swap` event) and `AggregatedSwap` for a multi-hop one (`>= 2`), from the
/// transfer legs, rather than letting it degrade to `BatchTransfer`. Status is
/// `PartiallyProven` (Medium): the swap is inferred from the registry swap event(s)
/// plus the routed-transfer structure, not from a structurally-closed exchange.
pub(crate) fn rule_infrastructure_routed_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if !is_infrastructure_routed_swap(ctx) {
        return None;
    }
    let primary = ctx.value_motifs();
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    let kind = if ctx.registry_swap_event_count == 1 {
        IntentKind::Swap
    } else {
        IntentKind::AggregatedSwap
    };
    Some(ctx.build_intent(
        kind,
        primary,
        secondary,
        Some(IntentStatus::PartiallyProven),
    ))
}

pub(crate) fn rule_liquidation_with_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let liquidates = ctx.motifs_of_kind(MotifKind::Liquidate);
    if liquidates.len() != 1 {
        return None;
    }

    let liquidate = liquidates[0];
    let mut exchange_motifs: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| motif.id != liquidate.id)
        .filter(|motif| is_exchange_or_arbitrage_kind(motif.kind))
        .filter(|motif| same_actor(liquidate, motif))
        .collect();
    if exchange_motifs.is_empty() {
        return None;
    }
    exchange_motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
    let mut primary = vec![liquidate];
    primary.extend(exchange_motifs);
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();

    Some(ctx.build_intent(IntentKind::LiquidationArbitrage, primary, secondary, None))
}

// lending deposit with transfers, for MVP we only says its a lending deposit if there are transfers

pub(crate) fn rule_lending_deposit_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let deposit = ctx
        .motifs_of_kind(MotifKind::LendingDeposit)
        .into_iter()
        .next()?;

    // A transfer belongs to this deposit if it shares the depositor's actor OR it
    // moves value into the same protocol contract the deposit targets. The latter
    // covers a supply-on-behalf, where the caller funds the transfer but the
    // deposit's actor is a different `onBehalf` beneficiary — funder ≠ beneficiary,
    // yet both legs touch the same lending pool. Without it such a supply degrades
    // to `Batch`.
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|motif| same_actor(deposit, motif) || shares_counterparty(deposit, motif))
        .collect();

    // We must have at least one transfer that likely belongs to this deposit
    if transfers.is_empty() {
        return None;
    }

    let mut primary = vec![deposit];
    primary.extend(transfers);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();

    Some(ctx.build_intent(IntentKind::LendingDeposit, primary, secondary, None))
}

/// A lending withdrawal (`LendingWithdraw` is the deliberate action) with its
/// mechanical legs — the aToken burn / underlying transfer, and a native unwrap
/// when withdrawing ETH via a gateway. Unlike the deposit rule it does NOT require
/// same-actor legs: a gateway-mediated withdrawal has the gateway (not the EOA) on
/// the transfer/unwrap legs. The withdraw motif alone is sufficient.
pub(crate) fn rule_lending_withdraw_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let withdraw = ctx
        .motifs_of_kind(MotifKind::LendingWithdraw)
        .into_iter()
        .next()?;
    let mut primary = vec![withdraw];
    primary.extend(
        ctx.value_motifs()
            .into_iter()
            .filter(|motif| motif.id != withdraw.id && is_ancillary_value_kind(motif.kind)),
    );
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::LendingWithdraw, primary, secondary, None))
}

/// A borrow (`Borrow` is the deliberate action) with its mechanical legs — the
/// debt-token mint and the borrowed-asset transfer, plus a native unwrap when
/// borrowing ETH via a gateway. Same shape as the withdraw rule.
pub(crate) fn rule_borrow_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let borrow = ctx.motifs_of_kind(MotifKind::Borrow).into_iter().next()?;
    let mut primary = vec![borrow];
    primary.extend(
        ctx.value_motifs()
            .into_iter()
            .filter(|motif| motif.id != borrow.id && is_ancillary_value_kind(motif.kind)),
    );
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Borrow, primary, secondary, None))
}

/// A DEX limit/intent order placement (e.g. CoW Protocol EthFlow): the
/// `DexLimitOrderPlacement` motif is the deliberate action and the asset that is
/// escrowed into the order contract is its ancillary leg (a `LinearTransfer` /
/// native unwrap). The escrow is pending solver settlement in a later block, so
/// this must outrank `simple_transfer` — the outflow is committed, not spent.
pub(crate) fn rule_dex_limit_order_placement(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let placement = ctx
        .motifs_of_kind(MotifKind::DexLimitOrderPlacement)
        .into_iter()
        .next()?;
    let mut primary = vec![placement];
    primary.extend(
        ctx.value_motifs()
            .into_iter()
            .filter(|motif| motif.id != placement.id && is_ancillary_value_kind(motif.kind)),
    );
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::DexLimitOrderPlacement, primary, secondary, None))
}

pub(crate) fn rule_liquidity_provision_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // An Aave aToken `Mint` shares the Uniswap-V2 `Mint` topic0, producing a spurious
    // Candidate `LiquidityAdd` on Aave repay/borrow flows (e.g. repay-with-collateral,
    // where interest aTokens are minted to the treasury). A genuine liquidity
    // provision never repays or opens debt, so defer to a debt action when present.
    if !ctx.motifs_of_kind(MotifKind::Repay).is_empty()
        || !ctx.motifs_of_kind(MotifKind::Borrow).is_empty()
    {
        return None;
    }
    let liquidity_adds = ctx
        .motifs_of_kind(MotifKind::LiquidityAdd)
        .into_iter()
        .next()?;
    let liquidity_add_actor = liquidity_adds.actor;
    // The mint is the deliberate action; same-actor token transfers are the
    // funding legs. Any other value motifs (e.g. a ratio-adjustment swap) are
    // instrumental and become secondary. Mirrors `rule_liquidity_removal_with_transfers`:
    // a liquidity add alone is sufficient to classify as provision.
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|m| m.actor == liquidity_add_actor)
        .collect();
    let mut primary = vec![liquidity_adds];
    primary.extend(transfers);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::LiquidityProvision, primary, secondary, None))
}

pub(crate) fn rule_liquidity_removal_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let mut removals = ctx.motifs_of_kind(MotifKind::LiquidityRemove);
    if removals.is_empty() {
        return None;
    }
    removals.sort_by_key(|m| m.status != MotifStatus::Proven);
    let removal = removals[0];

    let ancillaries: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| motif.id != removal.id)
        .collect();

    let mut primary = vec![removal];
    primary.extend(ancillaries);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();

    Some(ctx.build_intent(IntentKind::LiquidityRemoval, primary, secondary, None))
}
pub(crate) fn rule_liquidation_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let liquidations = ctx.motifs_of_kind(MotifKind::Liquidate);
    if liquidations.is_empty() {
        return None;
    }
    let round_trips = ctx.motifs_of_kind(MotifKind::StructuralRoundTrip);
    if round_trips.is_empty() {
        return None;
    }
    let liquidation = liquidations[0];
    let mut primary = vec![liquidation];
    if let Some(convergence) = ctx
        .motifs_of_kind(MotifKind::CrossPoolPriceConvergence)
        .into_iter()
        .find(|motif| same_actor(liquidation, motif))
    {
        primary.push(convergence);
    }
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::LiquidationArbitrage, primary, secondary, None))
}

/// An MEV bundle: a liquidation packaged with two or more independent trading
/// strategies (arbitrage routes / directional swaps) in one transaction. This is
/// more than a single liquidation-with-exit-swap (`LiquidationArbitrage`), so we
/// require at least two exchange-kind motifs alongside the liquidation.
pub(crate) fn rule_mev_bundle(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let liquidations = ctx.motifs_of_kind(MotifKind::Liquidate);
    if liquidations.is_empty() {
        return None;
    }
    let exchanges: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| is_exchange_kind(motif.kind))
        .collect();
    if exchanges.len() < 2 {
        return None;
    }

    let mut primary = liquidations;
    primary.extend(exchanges);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::MevBundle, primary, secondary, None))
}

/// A contract sweeping its native/wrapped balance to its owner: an operating
/// contract (`tx.to` that re-dispatches) unwraps WETH→ETH and forwards it, with
/// no exchange or cycle. Distinct from a user unwrapping their own balance
/// (`NativeUnwrapOnly`), which has the signer — not a contract — as the actor.
pub(crate) fn rule_owner_treasury_sweep(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // Only contract-operated transactions qualify; a user's own unwrap stays
    // `NativeUnwrapOnly`.
    ctx.attribution.operating_subject?;
    let unwraps = ctx.motifs_of_kind(MotifKind::IdentityUnwrap);
    if unwraps.is_empty() {
        return None;
    }
    // No trading: any exchange or cycle motif disqualifies a pure sweep.
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| is_exchange_kind(motif.kind) || is_cycle_envelope_kind(motif.kind))
    {
        return None;
    }

    let primary: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| {
            motif.kind == MotifKind::IdentityUnwrap
                || is_ancillary_value_kind(motif.kind)
                || motif.kind == MotifKind::ClosedValueFlow
        })
        .collect();
    if primary.is_empty() {
        return None;
    }
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::TreasurySweep, primary, secondary, None))
}

pub(crate) fn rule_liquidity_removal_with_exchange(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let removals = ctx.motifs_of_kind(MotifKind::LiquidityRemove);
    if removals.is_empty() {
        return None;
    }
    let removal = removals[0];
    let exchanges: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| motif.id != removal.id && is_exchange_kind(motif.kind))
        .collect();
    if exchanges.is_empty() {
        return None;
    }
    if ctx.value_motifs().iter().any(|motif| {
        motif.id != removal.id
            && !is_exchange_kind(motif.kind)
            && !is_ancillary_value_kind(motif.kind)
    }) {
        return None;
    }

    let ancillaries: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| motif.id != removal.id && !is_exchange_kind(motif.kind))
        .collect();

    let mut primary = vec![removal];
    primary.extend(exchanges);
    primary.extend(ancillaries);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();

    Some(ctx.build_intent(IntentKind::LiquidityRemoval, primary, secondary, None))
}

pub(crate) fn rule_repay_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let repay = ctx.motifs_of_kind(MotifKind::Repay).into_iter().next()?;
    // The repay is the deliberate action; its mechanical legs — the debt-token burn,
    // the funding transfer, and (for a repay-with-collateral) the flash-funded swap
    // of collateral into the debt asset — are ancillary. Unlike the original rule
    // this does NOT require same-actor legs: a repay-with-collateral routes the legs
    // through an adapter, not the borrower. The repay motif alone is sufficient,
    // mirroring `rule_lending_withdraw_with_transfers`.
    let mut primary = vec![repay];
    primary.extend(
        ctx.value_motifs()
            .into_iter()
            .filter(|motif| motif.id != repay.id && is_ancillary_value_kind(motif.kind)),
    );
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::Repay, primary, secondary, None))
}
pub(crate) fn rule_loan_refinanced_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let refinances = ctx
        .motifs_of_kind(MotifKind::LoanRefinanced)
        .into_iter()
        .next()?;
    let refinances_actor = refinances.actor;
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|m| m.actor == refinances_actor)
        .collect();

    if transfers.is_empty() {
        return None;
    }
    let mut primary = vec![refinances];
    primary.extend(transfers);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::LoanRefinanced, primary, secondary, None))
}
/// Motif kinds that are the payment *mechanics* of a marketplace settlement and are
/// absorbed into an NFT-sale/purchase intent: the transfer legs to the seller and fee
/// recipients, the native wrap/unwrap, the single-lane `ClosedValueFlow` payment
/// shadow, and the `StructuralExchange` that L3 forms from the NFT↔payment legs
/// (structurally the sale itself). A *named, decoded* DeFi action (`ProtocolSwap`,
/// `…MultiHopExchange`, lending, bridge, LP) is NOT here, so a genuinely compound tx
/// still defers to `rule_batch`.
fn is_nft_settlement_mechanics_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::LinearTransfer
            | MotifKind::IdentityWrap
            | MotifKind::IdentityUnwrap
            | MotifKind::ClosedValueFlow
            | MotifKind::StructuralExchange
    )
}

pub(crate) fn rule_nft_sale_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // A marketplace fill can emit several orders (a Seaport bid-acceptance emits two
    // `OrderFulfilled` logs — the buyer's and the seller's — so two `NftSale` motifs).
    // Take them all as the primary action, then absorb the settlement payment legs.
    let sales = ctx.motifs_of_kind(MotifKind::NftSale);
    if sales.is_empty() {
        return None;
    }
    let sale_ids: Vec<_> = sales.iter().map(|m| m.id).collect();
    let mut primary = sales;
    primary.extend(ctx.value_motifs().into_iter().filter(|motif| {
        !sale_ids.contains(&motif.id) && is_nft_settlement_mechanics_kind(motif.kind)
    }));
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    // A value motif that is neither a sale nor settlement mechanics is a genuinely
    // different action (a decoded DEX swap, lending, bridge, …) — defer to `rule_batch`.
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| !primary_ids.contains(&motif.id))
    {
        return None;
    }
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    // Buyer vs seller from the actor's own outcome: if the authority (the EOA) ended
    // the transaction holding the NFT, it bought; otherwise it sold. This is robust to
    // multi-order settlements where each order's offerer differs.
    let kind = if ctx.authority_acquired_nft {
        IntentKind::NftPurchase
    } else {
        IntentKind::NftSale
    };
    Some(ctx.build_intent(kind, primary, secondary, None))
}
pub(crate) fn rule_leveraged_position_open(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let borrow = ctx.motifs_of_kind(MotifKind::Borrow).into_iter().next()?;
    let deposit = ctx
        .motifs_of_kind(MotifKind::LendingDeposit)
        .into_iter()
        .find(|motif| same_actor(borrow, motif))?;
    let primary = sorted_motifs(vec![borrow, deposit]);
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| {
            !primary_ids.contains(&motif.id)
                && matches!(
                    motif.kind,
                    MotifKind::ProtocolSwap
                        | MotifKind::StructuralExchange
                        | MotifKind::ProtocolSplitSwap
                        | MotifKind::ProtocolMultiHopExchange
                        | MotifKind::StructuralSplitExchange
                        | MotifKind::StructuralMultiHopExchange
                        | MotifKind::CrossPoolPriceConvergence
                )
        })
        .collect();
    Some(ctx.build_intent(IntentKind::LeveragedPositionOpen, primary, secondary, None))
}

pub(crate) fn rule_leveraged_position_close(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let repay = ctx.motifs_of_kind(MotifKind::Repay).into_iter().next()?;
    let withdraw = ctx
        .motifs_of_kind(MotifKind::LendingWithdraw)
        .into_iter()
        .find(|motif| same_actor(repay, motif))?;
    Some(ctx.build_intent(
        IntentKind::LeveragedPositionClose,
        sorted_motifs(vec![repay, withdraw]),
        Vec::new(),
        None,
    ))
}

pub(crate) fn rule_batch(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let values = ctx.value_motifs();
    if values.len() <= 1 {
        return None;
    }
    // Single LP remove/add envelopes with pool-routed transfers are not generic batches.
    if is_single_defi_envelope(&values) {
        return None;
    }
    Some(ctx.build_intent(IntentKind::Batch, values, ctx.approval_motifs(), None))
}

fn rule_unknown_complex_flow(ctx: &GrammarCtx<'_>) -> Intent {
    // dbg!(ctx);
    ctx.build_intent(
        IntentKind::UnknownComplexFlow,
        ctx.value_motifs(),
        ctx.approval_motifs(),
        Some(IntentStatus::UnknownComplex),
    )
}

fn sorted_motifs(mut motifs: Vec<&Motif>) -> Vec<&Motif> {
    motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
    motifs.dedup_by_key(|motif| motif.id);
    motifs
}

fn same_actor(left: &Motif, right: &Motif) -> bool {
    match (left.actor, right.actor) {
        (Some(left), Some(right)) => left == right,
        (None, None) => true,
        (Some(_), None) => is_ancillary_value_kind(right.kind),
        (None, Some(_)) => is_ancillary_value_kind(left.kind),
    }
}

/// Whether two motifs touch a common counterparty contract — e.g. a funding
/// `LinearTransfer` into the same lending pool a `LendingDeposit` targets. Used to
/// stitch a deposit's funding leg even when funder ≠ beneficiary (supply-on-behalf).
fn shares_counterparty(left: &Motif, right: &Motif) -> bool {
    !left.counterparties.is_empty()
        && right
            .counterparties
            .iter()
            .any(|addr| left.counterparties.contains(addr))
}

fn has_arbitrage_route_evidence(ctx: &GrammarCtx<'_>) -> bool {
    !arbitrage_route_motifs(ctx).is_empty()
}

fn arbitrage_route_motifs<'a>(ctx: &'a GrammarCtx<'a>) -> Vec<&'a Motif> {
    let mut primary = Vec::new();
    for kind in [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralSplitExchange,
        MotifKind::ProtocolSwap,
        MotifKind::StructuralExchange,
    ] {
        primary.extend(ctx.motifs_of_kind(kind));
    }
    primary.sort_by_key(|motif| (motif.scope_id, motif.id));
    primary.dedup_by_key(|motif| motif.id);
    primary
}

fn has_flash_loan_semantic_scope(ctx: &GrammarCtx<'_>) -> bool {
    ctx.semantic_scopes.values().flatten().any(|scope| {
        matches!(
            scope.kind,
            SemanticScopeKind::FlashLoanEnvelopeCandidate { .. }
        )
    })
}
