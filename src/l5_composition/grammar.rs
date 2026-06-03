//! Deterministic ordered L5 grammar.
//!
//! Rules in this module are evaluated in a fixed priority order. The first
//! matching rule emits the transaction intent; later rules are not considered.
//! All motif iteration is sorted by `(scope_id, id)` before matching.

use std::collections::BTreeMap;

use crate::l1_evidence::Evidence;
use crate::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use crate::l4_meaning::{Motif, MotifKind, MotifStatus, SemanticScope, SemanticScopeKind};

use super::classify::{
    is_ancillary_value_kind, is_dominant_defi_value_kind, is_exchange_kind,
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
    let ctx = GrammarCtx::new(motifs, semantic_scopes, attribution, classifier_version);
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

pub(crate) fn rule_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
    let swaps: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| is_single_swap_kind(motif.kind))
        .collect();
    if swaps.len() != 1 {
        return None;
    }
    let swap = swaps[0];
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| motif.id != swap.id && !is_ancillary_value_kind(motif.kind))
    {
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

pub(crate) fn rule_taxed_sell(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    // println!("rule_taxed_sell: {:?}", ctx.motifs);
    let tax = ctx
        .motifs_of_kind(MotifKind::TaxExtraction)
        .into_iter()
        .next()?;
    let sell = ctx.value_motifs().into_iter().find(|motif| {
        motif.id != tax.id
            && matches!(
                motif.kind,
                MotifKind::ProtocolSwap | MotifKind::StructuralExchange | MotifKind::LinearTransfer
            )
    });

    let mut primary = sell.map_or_else(|| vec![tax], |sell| vec![sell, tax]);
    primary.sort_by_key(|motif| (motif.scope_id, motif.id));
    let primary_ids: Vec<_> = primary.iter().map(|motif| motif.id).collect();
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| !primary_ids.contains(&motif.id))
        .collect();
    Some(ctx.build_intent(IntentKind::TaxedSell, primary, secondary, None))
}

pub(crate) fn rule_bridge_deposit_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let deposits = ctx.motifs_of_kind(MotifKind::BridgeDepositLocal);
    if deposits.len() != 1 {
        return None;
    }
    let deposit = deposits[0];
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| motif.id != deposit.id && !is_ancillary_value_kind(motif.kind))
    {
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
    let exchanges: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| is_exchange_kind(motif.kind))
        .collect();
    if exchanges.len() < 2 {
        return None;
    }
    let exchange_ids: std::collections::BTreeSet<_> = exchanges.iter().map(|m| m.id).collect();
    if ctx
        .value_motifs()
        .iter()
        .any(|motif| !exchange_ids.contains(&motif.id) && !is_ancillary_value_kind(motif.kind))
    {
        return None;
    }

    let ancillaries: Vec<_> = ctx
        .value_motifs()
        .into_iter()
        .filter(|motif| !exchange_ids.contains(&motif.id))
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
    let route = [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralSplitExchange,
    ]
    .into_iter()
    .find_map(|kind| ctx.motifs_of_kind(kind).into_iter().next())?;

    let primary = vec![route];
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| motif.id != route.id)
        .collect();
    Some(ctx.build_intent(IntentKind::AggregatedSwap, primary, secondary, None))
}

pub(crate) fn rule_arbitrage_from_convergence_or_cycle(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if mechanism_vetoes_arbitrage(ctx) {
        return None;
    }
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

pub(crate) fn rule_arbitrage_from_cycle_and_route(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if mechanism_vetoes_arbitrage(ctx) {
        return None;
    }
    let has_cycle = !ctx.motifs_of_kind(MotifKind::CyclicExchange).is_empty()
        || !ctx.motifs_of_kind(MotifKind::CyclicArbitrage).is_empty();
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
    if mechanism_vetoes_arbitrage(ctx) {
        return None;
    }
    let flash_loans = ctx.motifs_of_kind(MotifKind::FlashLoan);
    let cyclic_arbs = ctx.motifs_of_kind(MotifKind::CyclicArbitrage);
    let primary = if !flash_loans.is_empty() {
        vec![flash_loans[0]]
    } else if !cyclic_arbs.is_empty() && has_arbitrage_route_evidence(ctx) {
        vec![cyclic_arbs[0]]
    } else {
        return None;
    };
    let primary_id = primary[0].id;
    let secondary = ctx
        .motifs
        .iter()
        .copied()
        .filter(|motif| motif.id != primary_id)
        .collect();
    Some(ctx.build_intent(IntentKind::Arbitrage, primary, secondary, None))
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

    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|motif| same_actor(deposit, motif))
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

pub(crate) fn rule_liquidity_provision_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let liquidity_adds = ctx
        .motifs_of_kind(MotifKind::LiquidityAdd)
        .into_iter()
        .next()?;
    let liquidity_add_actor = liquidity_adds.actor;
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|m| m.actor == liquidity_add_actor)
        .collect();
    if transfers.is_empty() {
        return None;
    }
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
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .filter(|motif| same_actor(repay, motif))
        .collect();
    if transfers.is_empty() {
        return None;
    }
    let mut primary = vec![repay];
    primary.extend(transfers);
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
pub(crate) fn rule_nft_sale_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let sales = ctx.motifs_of_kind(MotifKind::NftSale).into_iter().next()?;
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .collect();
    if transfers.is_empty() {
        return None;
    }
    let mut primary = vec![sales];
    primary.extend(transfers);
    let primary_ids: Vec<_> = primary.iter().map(|m| m.id).collect();
    let secondary: Vec<_> = ctx
        .motifs
        .iter()
        .copied()
        .filter(|m| !primary_ids.contains(&m.id))
        .collect();
    Some(ctx.build_intent(IntentKind::NftSale, primary, secondary, None))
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

pub(crate) fn mechanism_vetoes_arbitrage(ctx: &GrammarCtx<'_>) -> bool {
    !ctx.motifs_of_kind(MotifKind::TaxExtraction).is_empty()
}

fn has_arbitrage_route_evidence(ctx: &GrammarCtx<'_>) -> bool {
    [
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralSplitExchange,
    ]
    .into_iter()
    .any(|kind| !ctx.motifs_of_kind(kind).is_empty())
}
