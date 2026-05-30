//! Deterministic ordered L5 grammar.
//!
//! Rules in this module are evaluated in a fixed priority order. The first
//! matching rule emits the transaction intent; later rules are not considered.
//! All motif iteration is sorted by `(scope_id, id)` before matching.

use std::collections::BTreeMap;

use alloy_primitives::Address;

use crate::l1_evidence::Evidence;
use crate::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use crate::l4_meaning::{
    ClaimConfidence, Motif, MotifId, MotifKind, MotifStatus, SemanticScope, SemanticScopeKind,
};

use super::intent::{Intent, IntentKind, IntentProvenance, IntentStatus};

const ROOT_SCOPE_ID: ScopeId = 0;
const GRAMMAR_VERSION: u32 = 1;

/// Compose the primary transaction-level intent with the L5 v1 grammar.
#[must_use]
pub fn compose_primary_intent(
    motifs: &[Motif],
    semantic_scopes: &BTreeMap<ScopeId, Vec<SemanticScope>>,
    evidence: &Evidence,
    attribution: &AttributionContext,
    classifier_version: u32,
) -> Intent {
    let mut sorted_motifs: Vec<&Motif> = motifs.iter().collect();
    sorted_motifs.sort_by_key(|motif| (motif.scope_id, motif.id));

    let ctx = GrammarCtx {
        motifs: sorted_motifs,
        semantic_scopes,
        attribution,
        classifier_version,
    };
    if evidence.tx.to.is_none() && ctx.motifs.is_empty() {
        return ctx.build_empty_value_intent(IntentKind::ContractDeployment);
    }
    rule_transaction_reverted(&ctx)
        .or_else(|| rule_multi_user_operation_unsupported(&ctx))
        .or_else(|| rule_simple_transfer(&ctx))
        .or_else(|| rule_swap_with_transfers(&ctx))
        .or_else(|| rule_swap(&ctx))
        .or_else(|| rule_exchange_route(&ctx))
        .or_else(|| rule_structural_exchange_only(&ctx))
        .or_else(|| rule_arbitrage(&ctx))
        .or_else(|| rule_arbitrage_from_convergence_or_cycle(&ctx))
        .or_else(|| rule_arbitrage_from_cycle_and_route(&ctx))
        .or_else(|| rule_aggregated_swap_or_arbitrage(&ctx))
        .or_else(|| rule_aggregated_swap_with_transfers(&ctx))
        .or_else(|| rule_aggregated_swap(&ctx))
        .or_else(|| rule_cyclic_exchange(&ctx))
        .or_else(|| rule_liquidation_with_swap(&ctx))
        .or_else(|| rule_leveraged_position_open(&ctx))
        .or_else(|| rule_leveraged_position_close(&ctx))
        .or_else(|| rule_lending_deposit_with_transfers(&ctx))
        .or_else(|| rule_repay_with_transfers(&ctx))
        .or_else(|| rule_loan_refinanced_with_transfers(&ctx))
        .or_else(|| rule_nft_sale_with_transfers(&ctx))
        .or_else(|| rule_liquidity_provision_with_transfers(&ctx))
        .or_else(|| rule_liquidity_removal_with_transfers(&ctx))
        .or_else(|| rule_liquidity_removal_with_exchange(&ctx))
        .or_else(|| rule_bridge_deposit_with_transfers(&ctx))
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::LiquidityAdd,
                IntentKind::LiquidityProvision,
            )
        })
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::LiquidityRemove,
                IntentKind::LiquidityRemoval,
            )
        })
        .or_else(|| {
            rule_single_value_motif(&ctx, MotifKind::LendingDeposit, IntentKind::LendingDeposit)
        })
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::LendingWithdraw,
                IntentKind::LendingWithdraw,
            )
        })
        .or_else(|| {
            rule_single_value_motif(&ctx, MotifKind::LoanRefinanced, IntentKind::LoanRefinanced)
        })
        .or_else(|| rule_single_value_motif(&ctx, MotifKind::Borrow, IntentKind::Borrow))
        .or_else(|| rule_single_value_motif(&ctx, MotifKind::Repay, IntentKind::Repay))
        .or_else(|| rule_single_value_motif(&ctx, MotifKind::Liquidate, IntentKind::Liquidation))
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::BridgeDepositLocal,
                IntentKind::BridgeOutLocal,
            )
        })
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::BridgeWithdrawLocal,
                IntentKind::BridgeInLocal,
            )
        })
        .or_else(|| rule_single_value_motif(&ctx, MotifKind::NftSale, IntentKind::NftSale))
        .or_else(|| {
            rule_single_value_motif(
                &ctx,
                MotifKind::NftPaymentCandidate,
                IntentKind::NftPurchase,
            )
        })
        .or_else(|| rule_single_value_motif(&ctx, MotifKind::NftSale, IntentKind::NftSale))
        .or_else(|| rule_unwrap_with_transfers(&ctx))
        .or_else(|| rule_native_unwrap_only(&ctx))
        .or_else(|| rule_native_wrap_only(&ctx))
        .or_else(|| rule_approval_only(&ctx))
        .or_else(|| rule_approval_and_action(&ctx))
        .or_else(|| rule_batch_transfer(&ctx))
        .or_else(|| rule_batch(&ctx))
        .or_else(|| rule_non_economic(&ctx))
        .unwrap_or_else(|| rule_unknown_complex_flow(&ctx))
}

#[derive(Debug)]
struct GrammarCtx<'a> {
    motifs: Vec<&'a Motif>,
    semantic_scopes: &'a BTreeMap<ScopeId, Vec<SemanticScope>>,
    attribution: &'a AttributionContext,
    classifier_version: u32,
}

impl GrammarCtx<'_> {
    fn motifs_of_kind(&self, kind: MotifKind) -> Vec<&Motif> {
        self.motifs
            .iter()
            .copied()
            .filter(|motif| motif.kind == kind)
            .collect()
    }

    fn approval_motifs(&self) -> Vec<&Motif> {
        self.motifs
            .iter()
            .copied()
            .filter(|motif| is_approval_kind(motif.kind))
            .collect()
    }

    fn value_motifs(&self) -> Vec<&Motif> {
        self.motifs
            .iter()
            .copied()
            .filter(|motif| is_value_kind(motif.kind))
            .collect()
    }

    fn other_value_motifs(&self, kind: MotifKind) -> Vec<&Motif> {
        self.value_motifs()
            .into_iter()
            .filter(|motif| motif.kind != kind)
            .collect()
    }

    fn build_intent(
        &self,
        kind: IntentKind,
        primary: Vec<&Motif>,
        secondary: Vec<&Motif>,
        status_override: Option<IntentStatus>,
    ) -> Intent {
        let status = status_override.unwrap_or_else(|| status_from_primary(&primary));
        let primary_motifs = motif_ids(primary.iter().copied());
        let secondary_motifs = motif_ids(secondary.into_iter());
        let actor = resolve_actor(self, &primary);

        Intent {
            id: 0,
            kind,
            status,
            confidence: confidence_for_status(status),
            primary_motifs,
            secondary_motifs,
            actor,
            scope_id: ROOT_SCOPE_ID,
            provenance: IntentProvenance {
                grammar_version: GRAMMAR_VERSION,
                classifier_version: self.classifier_version,
            },
        }
    }

    fn build_empty_value_intent(&self, kind: IntentKind) -> Intent {
        Intent {
            id: 0,
            kind,
            status: IntentStatus::Proven,
            confidence: ClaimConfidence::High,
            primary_motifs: Vec::new(),
            secondary_motifs: Vec::new(),
            actor: None,
            scope_id: ROOT_SCOPE_ID,
            provenance: IntentProvenance {
                grammar_version: GRAMMAR_VERSION,
                classifier_version: self.classifier_version,
            },
        }
    }
}

fn rule_non_economic(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    ctx.motifs
        .is_empty()
        .then(|| ctx.build_empty_value_intent(IntentKind::NonEconomic))
}

fn rule_transaction_reverted(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_multi_user_operation_unsupported(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_approval_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let approvals = ctx.approval_motifs();
    if approvals.is_empty() || !ctx.value_motifs().is_empty() {
        return None;
    }
    Some(ctx.build_intent(IntentKind::ApprovalOnly, approvals, Vec::new(), None))
}

fn rule_approval_and_action(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_native_wrap_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let wraps = ctx.motifs_of_kind(MotifKind::IdentityWrap);
    if wraps.len() == 1 && ctx.other_value_motifs(MotifKind::IdentityWrap).is_empty() {
        return Some(ctx.build_intent(IntentKind::NativeWrapOnly, wraps, Vec::new(), None));
    }
    None
}

fn rule_native_unwrap_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let unwraps = ctx.motifs_of_kind(MotifKind::IdentityUnwrap);
    if unwraps.len() == 1 && ctx.other_value_motifs(MotifKind::IdentityUnwrap).is_empty() {
        return Some(ctx.build_intent(IntentKind::NativeUnwrapOnly, unwraps, Vec::new(), None));
    }
    None
}

fn rule_unwrap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_simple_transfer(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let transfers = ctx.motifs_of_kind(MotifKind::LinearTransfer);
    if transfers.len() == 1 && ctx.other_value_motifs(MotifKind::LinearTransfer).is_empty() {
        return Some(ctx.build_intent(IntentKind::SimpleTransfer, transfers, Vec::new(), None));
    }
    None
}

fn rule_batch_transfer(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let transfers = ctx.motifs_of_kind(MotifKind::LinearTransfer);
    if transfers.len() >= 2 && ctx.other_value_motifs(MotifKind::LinearTransfer).is_empty() {
        return Some(ctx.build_intent(IntentKind::BatchTransfer, transfers, Vec::new(), None));
    }
    None
}

fn rule_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_swap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_bridge_deposit_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_aggregated_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_aggregated_swap_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_exchange_route(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_structural_exchange_only(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_aggregated_swap_or_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let route = [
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

fn rule_arbitrage_from_convergence_or_cycle(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_arbitrage_from_cycle_and_route(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    if ctx.motifs_of_kind(MotifKind::CyclicExchange).is_empty() {
        return None;
    }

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
    dbg!(&primary);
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

fn rule_cyclic_exchange(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_arbitrage(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let flash_loans = ctx.motifs_of_kind(MotifKind::FlashLoan);
    let cyclic_arbs = ctx.motifs_of_kind(MotifKind::CyclicArbitrage);
    let primary = if !flash_loans.is_empty() {
        vec![flash_loans[0]]
    } else if !cyclic_arbs.is_empty() {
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

fn rule_liquidation_with_swap(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_lending_deposit_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_liquidity_provision_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_liquidity_removal_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let mut removals = ctx.motifs_of_kind(MotifKind::LiquidityRemove);
    if removals.is_empty() {
        return None;
    }
    removals.sort_by_key(|m| m.status != MotifStatus::Proven);
    let removal = removals[0];
    // if ctx.value_motifs().into_iter().sorted_by_key(|m| m.status != MotifStatus::Proven).next().is_some(|motif| {
    //         motif.id != removal.id && !is_ancillary_value_kind(motif.kind)
    //     }) {
    //     dbg!("value motif not matching");
    //     return None;
    // }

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

fn rule_liquidity_removal_with_exchange(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_repay_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_loan_refinanced_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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
fn rule_nft_sale_with_transfers(ctx: &GrammarCtx<'_>) -> Option<Intent> {
    let sales = ctx.motifs_of_kind(MotifKind::NftSale).into_iter().next()?;
    let sales_actor = sales.actor;
    let transfers: Vec<_> = ctx
        .motifs_of_kind(MotifKind::LinearTransfer)
        .into_iter()
        .collect();
    let _ = sales_actor;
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
fn rule_single_value_motif(
    ctx: &GrammarCtx<'_>,
    motif_kind: MotifKind,
    intent_kind: IntentKind,
) -> Option<Intent> {
    let motifs = ctx.motifs_of_kind(motif_kind);
    if motifs.len() == 1 && ctx.value_motifs().len() == 1 {
        return Some(ctx.build_intent(intent_kind, motifs, Vec::new(), None));
    }
    None
}

fn rule_leveraged_position_open(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_leveraged_position_close(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn rule_batch(ctx: &GrammarCtx<'_>) -> Option<Intent> {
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

fn is_approval_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ApprovalGrant
            | MotifKind::ApprovalRevoke
            | MotifKind::ApprovalForAllGrant
            | MotifKind::Permit
    )
}

fn is_value_kind(kind: MotifKind) -> bool {
    !is_approval_kind(kind) && kind != MotifKind::TransactionReverted
}

/// Fee, routing, and wrap legs that accompany a single dominant DeFi motif.
fn is_ancillary_value_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::LinearTransfer | MotifKind::IdentityWrap | MotifKind::IdentityUnwrap
    )
}

fn is_dominant_defi_value_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap
            | MotifKind::StructuralExchange
            | MotifKind::ProtocolSplitSwap
            | MotifKind::ProtocolMultiHopExchange
            | MotifKind::StructuralSplitExchange
            | MotifKind::StructuralMultiHopExchange
            | MotifKind::CrossPoolPriceConvergence
            | MotifKind::LiquidityAdd
            | MotifKind::LiquidityRemove
            | MotifKind::LendingDeposit
            | MotifKind::LendingWithdraw
            | MotifKind::Borrow
            | MotifKind::Repay
            | MotifKind::Liquidate
            | MotifKind::BridgeDepositLocal
            | MotifKind::BridgeWithdrawLocal
    )
}

fn is_single_defi_envelope(values: &[&Motif]) -> bool {
    let removals: Vec<_> = values
        .iter()
        .filter(|m| m.kind == MotifKind::LiquidityRemove)
        .collect();
    if removals.len() == 1
        && values
            .iter()
            .all(|m| m.id == removals[0].id || is_ancillary_value_kind(m.kind))
    {
        return true;
    }
    let adds: Vec<_> = values
        .iter()
        .filter(|m| m.kind == MotifKind::LiquidityAdd)
        .collect();
    if adds.len() == 1
        && values
            .iter()
            .all(|m| m.id == adds[0].id || is_ancillary_value_kind(m.kind))
    {
        return true;
    }
    let bridge_deposits: Vec<_> = values
        .iter()
        .filter(|m| m.kind == MotifKind::BridgeDepositLocal)
        .collect();
    if bridge_deposits.len() == 1
        && values
            .iter()
            .all(|m| m.id == bridge_deposits[0].id || is_ancillary_value_kind(m.kind))
    {
        return true;
    }
    let bridge_withdraws: Vec<_> = values
        .iter()
        .filter(|m| m.kind == MotifKind::BridgeWithdrawLocal)
        .collect();
    if bridge_withdraws.len() == 1
        && values
            .iter()
            .all(|m| m.id == bridge_withdraws[0].id || is_ancillary_value_kind(m.kind))
    {
        return true;
    }
    false
}

fn is_exchange_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap
            | MotifKind::StructuralExchange
            | MotifKind::ProtocolSplitSwap
            | MotifKind::ProtocolMultiHopExchange
            | MotifKind::StructuralSplitExchange
            | MotifKind::StructuralMultiHopExchange
            | MotifKind::CrossPoolPriceConvergence
    )
}

fn is_single_swap_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap | MotifKind::StructuralExchange
    )
}

fn is_exchange_or_arbitrage_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap
            | MotifKind::StructuralExchange
            | MotifKind::ProtocolSplitSwap
            | MotifKind::ProtocolMultiHopExchange
            | MotifKind::StructuralSplitExchange
            | MotifKind::StructuralMultiHopExchange
            | MotifKind::CrossPoolPriceConvergence
            | MotifKind::CyclicArbitrage
            | MotifKind::FlashLoan
    )
}

fn status_from_primary(primary: &[&Motif]) -> IntentStatus {
    if primary
        .iter()
        .any(|motif| motif.status == MotifStatus::Refused)
    {
        return IntentStatus::Refused;
    }
    if !primary.is_empty()
        && primary
            .iter()
            .all(|motif| motif.status == MotifStatus::Proven)
    {
        return IntentStatus::Proven;
    }
    IntentStatus::PartiallyProven
}

fn confidence_for_status(status: IntentStatus) -> ClaimConfidence {
    match status {
        IntentStatus::Proven => ClaimConfidence::High,
        IntentStatus::PartiallyProven => ClaimConfidence::Medium,
        IntentStatus::Refused | IntentStatus::Unsupported | IntentStatus::UnknownComplex => {
            ClaimConfidence::Low
        }
    }
}

fn resolve_actor(ctx: &GrammarCtx<'_>, primary: &[&Motif]) -> Option<Address> {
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

fn root_single_user_operation_sender(ctx: &GrammarCtx<'_>) -> Option<Address> {
    ctx.semantic_scopes
        .get(&ROOT_SCOPE_ID)?
        .iter()
        .find_map(|scope| match scope.kind {
            SemanticScopeKind::SingleUserOperation { sender, .. } => Some(sender),
            _ => None,
        })
}

fn motif_ids<'a>(motifs: impl Iterator<Item = &'a Motif>) -> Vec<MotifId> {
    let mut ids: Vec<_> = motifs.map(|motif| motif.id).collect();
    ids.sort();
    ids.dedup();
    ids
}

fn sorted_motifs(mut motifs: Vec<&Motif>) -> Vec<&Motif> {
    motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
    motifs.dedup_by_key(|motif| motif.id);
    motifs
}

fn same_actor(left: &Motif, right: &Motif) -> bool {
    match (left.actor, right.actor) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}
