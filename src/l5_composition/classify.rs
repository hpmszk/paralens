//! Motif taxonomy helpers used by L5 rules.

use crate::l4_meaning::{Motif, MotifKind};

pub(crate) fn is_approval_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ApprovalGrant
            | MotifKind::ApprovalRevoke
            | MotifKind::ApprovalForAllGrant
            | MotifKind::Permit
    )
}

pub(crate) fn is_value_kind(kind: MotifKind) -> bool {
    !is_approval_kind(kind) && kind != MotifKind::TransactionReverted
}

/// Fee, routing, and wrap legs that accompany a single dominant DeFi motif.
pub(crate) fn is_ancillary_value_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::LinearTransfer
            | MotifKind::IdentityWrap
            | MotifKind::IdentityUnwrap
    )
}

pub(crate) fn is_dominant_defi_value_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap
            | MotifKind::StructuralExchange
            | MotifKind::ProtocolSplitSwap
            | MotifKind::ProtocolMultiHopExchange
            | MotifKind::StructuralSplitExchange
            | MotifKind::StructuralMultiHopExchange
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

pub(crate) fn is_single_defi_envelope(values: &[&Motif]) -> bool {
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

pub(crate) fn is_exchange_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap
            | MotifKind::StructuralExchange
            | MotifKind::ProtocolSplitSwap
            | MotifKind::ProtocolMultiHopExchange
            | MotifKind::StructuralSplitExchange
            | MotifKind::StructuralMultiHopExchange
    )
}

pub(crate) fn is_single_swap_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ProtocolSwap | MotifKind::StructuralExchange
    )
}

/// Round-trip or closed-cycle motifs that indicate arbitrage rather than aggregated swapping.
pub(crate) fn is_cycle_envelope_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::CyclicExchange
            | MotifKind::CyclicArbitrage
            | MotifKind::StructuralRoundTrip
    )
}

pub(crate) fn is_exchange_or_arbitrage_kind(kind: MotifKind) -> bool {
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
