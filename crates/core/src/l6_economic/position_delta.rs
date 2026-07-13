//! Position-effect classification for L6.

use alloy_primitives::{Address, I256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::LaneId;
use crate::l3_structure::ScopeId;
use crate::l4_meaning::{Motif, MotifId, MotifKind};
use crate::l5_composition::{Intent, IntentId, IntentKind};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PositionEffect {
    Open,
    Increase,
    Decrease,
    Close,
    Modify,
    NoEffect,
    Unknown,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PositionKind {
    LpPosition,
    LendingPosition,
    DebtPosition,
    LeveragedPosition,
    BridgeReceivable,
    NftInventory,
    FlashLoanEnvelope,
    Liquidation,
    Authorization,
    /// An asset escrowed by an on-chain limit/intent order (e.g. CoW EthFlow),
    /// pending off-chain solver settlement in a later block. The outflow is
    /// committed, not spent.
    PendingOrder,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionKey {
    pub scope_id: ScopeId,
    pub kind: PositionKind,
    pub source: PositionSource,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PositionSource {
    Motif(MotifId),
    Intent(IntentId),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DebtDelta {
    pub asset: LaneId,
    pub signed_quantity: I256,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionDelta {
    pub subject: Option<Address>,
    pub key: PositionKey,
    pub effect: PositionEffect,
    pub asset_deltas: Vec<LaneId>,
    pub debt_deltas: Vec<DebtDelta>,
    pub evidence: Vec<EvidenceRef>,
}

pub trait PositionDeltaClassifier {
    fn position_deltas_from_motifs(&self, motifs: &[Motif]) -> Vec<PositionDelta>;
    fn position_deltas_from_intents(&self, intents: &[Intent]) -> Vec<PositionDelta>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultPositionDeltaClassifier;

impl PositionDeltaClassifier for DefaultPositionDeltaClassifier {
    fn position_deltas_from_motifs(&self, motifs: &[Motif]) -> Vec<PositionDelta> {
        position_deltas_from_motifs(motifs)
    }

    fn position_deltas_from_intents(&self, intents: &[Intent]) -> Vec<PositionDelta> {
        position_deltas_from_intents(intents)
    }
}

#[must_use]
pub fn position_deltas_from_motifs(motifs: &[Motif]) -> Vec<PositionDelta> {
    let mut deltas: Vec<_> = motifs
        .iter()
        .filter_map(|motif| {
            let (effect, kind) = classify_motif_position_effect(motif.kind);
            (effect != PositionEffect::NoEffect).then(|| PositionDelta {
                subject: motif.actor,
                key: PositionKey {
                    scope_id: motif.scope_id,
                    kind,
                    source: PositionSource::Motif(motif.id),
                },
                effect,
                asset_deltas: Vec::new(),
                debt_deltas: Vec::new(),
                evidence: motif.evidence.clone(),
            })
        })
        .collect();
    deltas.sort_by_key(|delta| (delta.key.scope_id, delta.key.source));
    deltas
}

#[must_use]
pub fn position_deltas_from_intents(intents: &[Intent]) -> Vec<PositionDelta> {
    let mut deltas: Vec<_> = intents
        .iter()
        .filter_map(|intent| {
            let (effect, kind) = classify_intent_position_effect(intent.kind);
            (effect != PositionEffect::NoEffect).then(|| PositionDelta {
                subject: intent.actor,
                key: PositionKey {
                    scope_id: intent.scope_id,
                    kind,
                    source: PositionSource::Intent(intent.id),
                },
                effect,
                asset_deltas: Vec::new(),
                debt_deltas: Vec::new(),
                evidence: Vec::new(),
            })
        })
        .collect();
    deltas.sort_by_key(|delta| (delta.key.scope_id, delta.key.source));
    deltas
}

#[must_use]
pub fn classify_motif_position_effect(kind: MotifKind) -> (PositionEffect, PositionKind) {
    match kind {
        MotifKind::LiquidityAdd => (PositionEffect::Open, PositionKind::LpPosition),
        MotifKind::LiquidityRemove => (PositionEffect::Decrease, PositionKind::LpPosition),
        MotifKind::LendingDeposit => (PositionEffect::Open, PositionKind::LendingPosition),
        MotifKind::LendingWithdraw => (PositionEffect::Decrease, PositionKind::LendingPosition),
        MotifKind::Borrow => (PositionEffect::Open, PositionKind::DebtPosition),
        MotifKind::Repay => (PositionEffect::Decrease, PositionKind::DebtPosition),
        MotifKind::LoanRefinanced => (PositionEffect::Modify, PositionKind::DebtPosition),
        MotifKind::Liquidate | MotifKind::LiquidationArbitrage => {
            (PositionEffect::Modify, PositionKind::Liquidation)
        }
        MotifKind::BridgeDepositLocal => (PositionEffect::Open, PositionKind::BridgeReceivable),
        MotifKind::BridgeWithdrawLocal => {
            (PositionEffect::Decrease, PositionKind::BridgeReceivable)
        }
        MotifKind::NftSale | MotifKind::NftPaymentCandidate => {
            (PositionEffect::Modify, PositionKind::NftInventory)
        }
        MotifKind::StructuralRoundTrip | MotifKind::FlashLoan => {
            (PositionEffect::Modify, PositionKind::FlashLoanEnvelope)
        }
        MotifKind::ClosedValueFlow => (PositionEffect::Unknown, PositionKind::Unknown),
        MotifKind::ApprovalGrant
        | MotifKind::ApprovalRevoke
        | MotifKind::ApprovalForAllGrant
        | MotifKind::Permit => (PositionEffect::NoEffect, PositionKind::Authorization),
        MotifKind::DexLimitOrderPlacement => (PositionEffect::Open, PositionKind::PendingOrder),
        MotifKind::LinearTransfer
        | MotifKind::StructuralExchange
        | MotifKind::ProtocolSwap
        | MotifKind::StructuralSplitExchange
        | MotifKind::ProtocolSplitSwap
        | MotifKind::StructuralMultiHopExchange
        | MotifKind::ProtocolMultiHopExchange
        | MotifKind::CrossPoolPriceConvergence
        | MotifKind::CyclicExchange
        | MotifKind::CyclicArbitrage
        | MotifKind::IdentityWrap
        | MotifKind::IdentityUnwrap
        | MotifKind::TransactionReverted => (PositionEffect::NoEffect, PositionKind::Unknown),
    }
}

#[must_use]
pub fn classify_intent_position_effect(kind: IntentKind) -> (PositionEffect, PositionKind) {
    match kind {
        IntentKind::LiquidityProvision => (PositionEffect::Open, PositionKind::LpPosition),
        IntentKind::LiquidityRemoval => (PositionEffect::Decrease, PositionKind::LpPosition),
        IntentKind::LendingDeposit => (PositionEffect::Open, PositionKind::LendingPosition),
        IntentKind::LendingWithdraw => (PositionEffect::Decrease, PositionKind::LendingPosition),
        IntentKind::Borrow => (PositionEffect::Open, PositionKind::DebtPosition),
        IntentKind::Repay => (PositionEffect::Decrease, PositionKind::DebtPosition),
        IntentKind::LeveragedPositionOpen => {
            (PositionEffect::Open, PositionKind::LeveragedPosition)
        }
        IntentKind::LeveragedPositionClose => {
            (PositionEffect::Decrease, PositionKind::LeveragedPosition)
        }
        IntentKind::LoanRefinanced => (PositionEffect::Modify, PositionKind::DebtPosition),
        IntentKind::Liquidation | IntentKind::LiquidationArbitrage => {
            (PositionEffect::Modify, PositionKind::Liquidation)
        }
        IntentKind::BridgeDeposit | IntentKind::BridgeOutLocal => {
            (PositionEffect::Open, PositionKind::BridgeReceivable)
        }
        IntentKind::BridgeInLocal => (PositionEffect::Decrease, PositionKind::BridgeReceivable),
        IntentKind::NftPurchase => (PositionEffect::Open, PositionKind::NftInventory),
        IntentKind::NftSale => (PositionEffect::Decrease, PositionKind::NftInventory),
        IntentKind::DexLimitOrderPlacement => (PositionEffect::Open, PositionKind::PendingOrder),
        IntentKind::Batch | IntentKind::UnknownComplexFlow | IntentKind::ApprovalAndAction => {
            (PositionEffect::Unknown, PositionKind::Unknown)
        }
        IntentKind::NonEconomic
        | IntentKind::ContractDeployment
        | IntentKind::ContractInteraction
        | IntentKind::SimpleTransfer
        | IntentKind::BatchTransfer
        | IntentKind::NativeWrapOnly
        | IntentKind::NativeUnwrapOnly
        | IntentKind::Swap
        | IntentKind::AggregatedSwap
        | IntentKind::StructuralExchangeOnly
        | IntentKind::CyclicExchange
        | IntentKind::Arbitrage
        | IntentKind::AtomicArbitrage
        | IntentKind::FlashFundedArbitrage
        | IntentKind::MevBundle
        | IntentKind::TreasurySweep
        | IntentKind::ApprovalOnly
        | IntentKind::NftTransfer
        | IntentKind::TransactionReverted => (PositionEffect::NoEffect, PositionKind::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_MOTIF_KINDS: &[MotifKind] = &[
        MotifKind::LinearTransfer,
        MotifKind::StructuralExchange,
        MotifKind::ProtocolSwap,
        MotifKind::StructuralSplitExchange,
        MotifKind::ProtocolSplitSwap,
        MotifKind::StructuralMultiHopExchange,
        MotifKind::ProtocolMultiHopExchange,
        MotifKind::CrossPoolPriceConvergence,
        MotifKind::CyclicExchange,
        MotifKind::ClosedValueFlow,
        MotifKind::CyclicArbitrage,
        MotifKind::IdentityWrap,
        MotifKind::IdentityUnwrap,
        MotifKind::StructuralRoundTrip,
        MotifKind::FlashLoan,
        MotifKind::LoanRefinanced,
        MotifKind::LiquidityAdd,
        MotifKind::LiquidityRemove,
        MotifKind::LiquidationArbitrage,
        MotifKind::LendingDeposit,
        MotifKind::LendingWithdraw,
        MotifKind::Borrow,
        MotifKind::Repay,
        MotifKind::Liquidate,
        MotifKind::BridgeDepositLocal,
        MotifKind::BridgeWithdrawLocal,
        MotifKind::NftSale,
        MotifKind::NftPaymentCandidate,
        MotifKind::ApprovalGrant,
        MotifKind::ApprovalRevoke,
        MotifKind::ApprovalForAllGrant,
        MotifKind::Permit,
        MotifKind::TransactionReverted,
    ];

    const ALL_INTENT_KINDS: &[IntentKind] = &[
        IntentKind::BridgeDeposit,
        IntentKind::NonEconomic,
        IntentKind::ContractDeployment,
        IntentKind::ContractInteraction,
        IntentKind::SimpleTransfer,
        IntentKind::BatchTransfer,
        IntentKind::NativeWrapOnly,
        IntentKind::NativeUnwrapOnly,
        IntentKind::Swap,
        IntentKind::AggregatedSwap,
        IntentKind::StructuralExchangeOnly,
        IntentKind::CyclicExchange,
        IntentKind::LiquidityProvision,
        IntentKind::LiquidityRemoval,
        IntentKind::LendingDeposit,
        IntentKind::LendingWithdraw,
        IntentKind::Borrow,
        IntentKind::Repay,
        IntentKind::Liquidation,
        IntentKind::LeveragedPositionOpen,
        IntentKind::LeveragedPositionClose,
        IntentKind::LiquidationArbitrage,
        IntentKind::Arbitrage,
        IntentKind::AtomicArbitrage,
        IntentKind::FlashFundedArbitrage,
        IntentKind::ApprovalOnly,
        IntentKind::ApprovalAndAction,
        IntentKind::BridgeOutLocal,
        IntentKind::BridgeInLocal,
        IntentKind::NftPurchase,
        IntentKind::NftSale,
        IntentKind::NftTransfer,
        IntentKind::LoanRefinanced,
        IntentKind::Batch,
        IntentKind::UnknownComplexFlow,
        IntentKind::TransactionReverted,
    ];

    #[test]
    fn every_motif_kind_has_position_effect_mapping() {
        for kind in ALL_MOTIF_KINDS {
            let _ = classify_motif_position_effect(*kind);
        }
    }

    #[test]
    fn every_intent_kind_has_position_effect_mapping() {
        for kind in ALL_INTENT_KINDS {
            let _ = classify_intent_position_effect(*kind);
        }
    }

    #[test]
    fn swaps_are_inventory_only_not_position_closures() {
        assert_eq!(
            classify_intent_position_effect(IntentKind::Swap),
            (PositionEffect::NoEffect, PositionKind::Unknown)
        );
    }

    #[test]
    fn liquidity_remove_is_position_decrease_not_realized_pnl() {
        assert_eq!(
            classify_intent_position_effect(IntentKind::LiquidityRemoval),
            (PositionEffect::Decrease, PositionKind::LpPosition)
        );
    }

    #[test]
    fn borrow_opens_debt_position() {
        assert_eq!(
            classify_intent_position_effect(IntentKind::Borrow),
            (PositionEffect::Open, PositionKind::DebtPosition)
        );
    }
}
