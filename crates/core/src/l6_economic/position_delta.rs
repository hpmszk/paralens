//! Position-effect classification for L6.

use alloy_primitives::{Address, I256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{EdgeId, LaneId, TVFG};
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

/// A signed change to the **asset** side of a position (supplied collateral, LP
/// principal, bridge receivable), in the asset's base units.
///
/// Signed from the *position's* perspective, not the actor's wallet: supplying
/// 4000 USDC is `+4000e6` here even though the actor's balance fell.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AssetDelta {
    pub asset: LaneId,
    pub signed_quantity: I256,
}

/// A signed change to the **debt** side of a position, in base units.
///
/// Also from the position's perspective: borrowing increases debt, repaying
/// decreases it.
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
    /// Signed changes to the position's asset side. Empty when the motif's
    /// quantities could not be attributed to this position (see
    /// [`attach_quantities`]).
    pub asset_deltas: Vec<AssetDelta>,
    /// Signed changes to the position's debt side.
    pub debt_deltas: Vec<DebtDelta>,
    /// The venue this position lives in, when the protocol identifies one —
    /// a Morpho Blue market id, for instance. `None` for protocols that expose
    /// no sub-venue, or when it could not be resolved.
    ///
    /// A position ledger keys on `(subject, protocol, venue, side, asset)`, so
    /// without this two markets on the same protocol would collapse into one
    /// balance.
    #[serde(default)]
    pub venue: Option<alloy_primitives::B256>,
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
                venue: None,
                evidence: motif.evidence.clone(),
            })
        })
        .collect();
    deltas.sort_by_key(|delta| (delta.key.scope_id, delta.key.source));
    deltas
}

/// The position sides one intent moves.
///
/// Almost every intent moves exactly one side, and
/// [`classify_intent_position_effect`] names it. **Leverage is the exception:
/// opening a leveraged position is, definitionally, a supply *and* a borrow.**
///
/// Emitting the single opaque `LeveragedPosition` that
/// [`classify_intent_position_effect`] returns loses both halves. That kind has
/// no [`position_side`], so no quantity is ever attributed to it, and the wallet
/// ledger's kind mapping skips it outright — so a `LeveragedPositionOpen`
/// produced *no* position accounting at all: neither the collateral supplied nor
/// the debt taken. For a product whose subject is levered capital, that is the
/// one transaction shape that must not vanish.
///
/// Splitting it into a `LendingPosition` and a `DebtPosition` is what makes the
/// gross/net split representable: the typed protocol passes then fill each side
/// independently, and the ledger carries supply and debt as separate balances
/// that never net against each other.
fn intent_position_sides(kind: IntentKind) -> Vec<(PositionEffect, PositionKind)> {
    match kind {
        IntentKind::LeveragedPositionOpen => vec![
            (PositionEffect::Open, PositionKind::LendingPosition),
            (PositionEffect::Open, PositionKind::DebtPosition),
        ],
        IntentKind::LeveragedPositionClose => vec![
            (PositionEffect::Decrease, PositionKind::LendingPosition),
            (PositionEffect::Decrease, PositionKind::DebtPosition),
        ],
        other => {
            let (effect, kind) = classify_intent_position_effect(other);
            if effect == PositionEffect::NoEffect {
                Vec::new()
            } else {
                vec![(effect, kind)]
            }
        }
    }
}

#[must_use]
pub fn position_deltas_from_intents(intents: &[Intent]) -> Vec<PositionDelta> {
    let mut deltas: Vec<_> = intents
        .iter()
        .flat_map(|intent| {
            intent_position_sides(intent.kind)
                .into_iter()
                .map(move |(effect, kind)| PositionDelta {
                    subject: intent.actor,
                    key: PositionKey {
                        scope_id: intent.scope_id,
                        kind,
                        source: PositionSource::Intent(intent.id),
                    },
                    effect,
                    asset_deltas: Vec::new(),
                    debt_deltas: Vec::new(),
                    venue: None,
                    evidence: Vec::new(),
                })
        })
        .collect();
    deltas.sort_by_key(|delta| (delta.key.scope_id, delta.key.source, delta.key.kind));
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

/// Fill in the quantities on position deltas from the motifs that produced them.
///
/// L5 intents carry a scope and an actor but no edges, so intent-derived
/// position deltas know *that* a position moved and not *by how much*. The
/// motifs in the same scope do carry the edges, and the TVFG carries the
/// amounts; this joins the two.
///
/// ## Sign convention
///
/// Quantities are signed from the **position's** perspective. The engine's
/// `input_edges` / `output_edges` are named for the operation, not the wallet:
/// `input_edges` are edges the actor **sends**, `output_edges` are edges the
/// actor **receives** (see `classify_actor_edges` in L4). So:
///
/// | motif | actor | asset side | debt side |
/// |---|---|---|---|
/// | `LendingDeposit` | sends | `+` | — |
/// | `LendingWithdraw` | receives | `-` | — |
/// | `Borrow` | receives | — | `+` |
/// | `Repay` | sends | — | `-` |
///
/// ## What is deliberately left empty
///
/// Liquidations, flash-loan envelopes, NFT inventory and pending orders are
/// skipped. A liquidation's actor is the *liquidator*, while the position that
/// moved belongs to the *borrower*, so attributing the liquidator's edges to
/// this delta's subject would be precisely wrong. An empty quantity list says
/// "not attributed"; a wrong one would be indistinguishable from a real
/// measurement.
pub fn attach_quantities(deltas: &mut [PositionDelta], motifs: &[Motif], tvfg: &TVFG) {
    use std::collections::BTreeMap;

    for delta in deltas.iter_mut() {
        let Some(side) = position_side(delta.key.kind) else {
            continue;
        };

        // Aggregate per lane so a multi-asset motif (an LP add, say) yields one
        // entry per asset, and repeated edges on one lane accumulate.
        let mut totals: BTreeMap<LaneId, I256> = BTreeMap::new();
        for motif in motifs
            .iter()
            .filter(|motif| motif.scope_id == delta.key.scope_id)
            .filter(|motif| motif_matches_side(motif.kind, side))
        {
            accumulate(
                &mut totals,
                tvfg,
                &motif.input_edges,
                sign_for(motif.kind, true),
            );
            accumulate(
                &mut totals,
                tvfg,
                &motif.output_edges,
                sign_for(motif.kind, false),
            );
        }

        let entries: Vec<(LaneId, I256)> = totals
            .into_iter()
            .filter(|(_, quantity)| !quantity.is_zero())
            .collect();
        match side {
            PositionSide::Asset => {
                delta.asset_deltas = entries
                    .into_iter()
                    .map(|(asset, signed_quantity)| AssetDelta {
                        asset,
                        signed_quantity,
                    })
                    .collect();
            }
            PositionSide::Debt => {
                delta.debt_deltas = entries
                    .into_iter()
                    .map(|(asset, signed_quantity)| DebtDelta {
                        asset,
                        signed_quantity,
                    })
                    .collect();
            }
        }
    }
}

/// Which side of a position a kind moves, or `None` when this layer cannot
/// attribute quantities to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PositionSide {
    Asset,
    Debt,
}

fn position_side(kind: PositionKind) -> Option<PositionSide> {
    match kind {
        PositionKind::LendingPosition
        | PositionKind::LpPosition
        | PositionKind::BridgeReceivable => Some(PositionSide::Asset),
        PositionKind::DebtPosition => Some(PositionSide::Debt),
        // See the "deliberately left empty" note above.
        PositionKind::LeveragedPosition
        | PositionKind::NftInventory
        | PositionKind::FlashLoanEnvelope
        | PositionKind::Liquidation
        | PositionKind::Authorization
        | PositionKind::PendingOrder
        | PositionKind::Unknown => None,
    }
}

/// Whether a motif contributes to the given side.
fn motif_matches_side(kind: MotifKind, side: PositionSide) -> bool {
    match classify_motif_position_effect(kind).1 {
        PositionKind::LendingPosition
        | PositionKind::LpPosition
        | PositionKind::BridgeReceivable => side == PositionSide::Asset,
        PositionKind::DebtPosition => side == PositionSide::Debt,
        _ => false,
    }
}

/// `+1` or `-1` for a motif's edges, given whether they are the actor's sends.
fn sign_for(kind: MotifKind, actor_sends: bool) -> i8 {
    // Sends add to the asset side and retire debt; receipts do the reverse.
    let positive = match classify_motif_position_effect(kind).1 {
        PositionKind::DebtPosition => !actor_sends,
        _ => actor_sends,
    };
    if positive {
        1
    } else {
        -1
    }
}

fn accumulate(
    totals: &mut std::collections::BTreeMap<LaneId, I256>,
    tvfg: &TVFG,
    edge_ids: &[EdgeId],
    sign: i8,
) {
    for edge_id in edge_ids {
        let Some(edge) = tvfg.edges.get(*edge_id as usize) else {
            continue;
        };
        // An amount too large for I256 is not representable as a signed delta;
        // skipping it leaves the list short rather than wrapping to a plausible
        // but wrong number.
        let Ok(magnitude) = I256::try_from(edge.amount) else {
            continue;
        };
        let signed = if sign >= 0 { magnitude } else { -magnitude };
        let slot = totals.entry(edge.asset).or_insert(I256::ZERO);
        *slot = slot.saturating_add(signed);
    }
}

/// Fill position quantities from decoded Morpho actions.
///
/// Morpho Blue's events are **asset-less** — `Supply`/`Borrow` identify the
/// market by id and never name a token — so the generic edge binding in
/// [`attach_quantities`] cannot resolve them, and every Morpho lending motif
/// reaches L6 with no edges at all. The decoded [`MorphoActionRef`] does carry
/// an exact `assets` amount and the position's owner, so quantities are
/// recovered by pairing each action against the one transfer that realized it.
///
/// Pairing rule: an edge matches an action when its amount equals the action's
/// `assets` and the address that moved value is the one the action names —
/// `caller` for inflows to the protocol (supply, repay), `receiver` for
/// outflows (withdraw, borrow). **Ambiguity is refused, not guessed**: if two
/// edges match one action, the action contributes nothing, because a plausible
/// wrong quantity is worse here than a missing one.
///
/// `Liquidate` is skipped for the same reason as in [`attach_quantities`] — the
/// actor is the liquidator while the position belongs to the borrower.
pub fn attach_morpho_quantities(
    deltas: &mut [PositionDelta],
    actions: &[crate::morpho::MorphoActionRef],
    tvfg: &TVFG,
) {
    use crate::morpho::MorphoAction;
    use std::collections::BTreeMap;

    if actions.is_empty() {
        return;
    }

    let mut asset_totals: BTreeMap<LaneId, I256> = BTreeMap::new();
    let mut debt_totals: BTreeMap<LaneId, I256> = BTreeMap::new();
    // Venues seen per side. A transaction touching two markets on one side
    // leaves the venue unset rather than attributing the balance to whichever
    // market happened to come first.
    let mut asset_venues: std::collections::BTreeSet<alloy_primitives::B256> =
        std::collections::BTreeSet::new();
    let mut debt_venues: std::collections::BTreeSet<alloy_primitives::B256> =
        std::collections::BTreeSet::new();

    for action in actions {
        // (position side, sign, whether the named address sends)
        let (side, positive, sends) = match action.action {
            MorphoAction::Supply | MorphoAction::SupplyCollateral => {
                (PositionSide::Asset, true, true)
            }
            MorphoAction::Withdraw | MorphoAction::WithdrawCollateral => {
                (PositionSide::Asset, false, false)
            }
            MorphoAction::Borrow => (PositionSide::Debt, true, false),
            MorphoAction::Repay => (PositionSide::Debt, false, true),
            MorphoAction::Liquidate => continue,
        };

        // Who moved the value: the funder on the way in, the payee on the way
        // out. These differ from the position owner in supply-on-behalf.
        let mover = if sends {
            action.caller.or(action.on_behalf)
        } else {
            action.receiver.or(action.on_behalf)
        };
        let Some(edge) = match_action_edge(tvfg, action.assets, mover, sends) else {
            continue;
        };

        let Ok(magnitude) = I256::try_from(edge.amount) else {
            continue;
        };
        let signed = if positive { magnitude } else { -magnitude };
        match side {
            PositionSide::Asset => asset_venues.insert(action.market_id),
            PositionSide::Debt => debt_venues.insert(action.market_id),
        };
        let totals = match side {
            PositionSide::Asset => &mut asset_totals,
            PositionSide::Debt => &mut debt_totals,
        };
        let slot = totals.entry(edge.asset).or_insert(I256::ZERO);
        *slot = slot.saturating_add(signed);
    }

    let single = |venues: &std::collections::BTreeSet<alloy_primitives::B256>| {
        (venues.len() == 1).then(|| *venues.iter().next().expect("len checked"))
    };
    apply_totals(
        deltas,
        PositionSide::Asset,
        &asset_totals,
        single(&asset_venues),
    );
    apply_totals(
        deltas,
        PositionSide::Debt,
        &debt_totals,
        single(&debt_venues),
    );
}

/// Find the single transfer that realized a Morpho action.
///
/// Two passes, most precise first:
///
/// 1. **Mover-scoped.** An edge of the right amount moved by the address the
///    action names. Precise, and the normal case.
/// 2. **Amount-unique.** When the named address did not move the tokens itself
///    — an ERC-4626 vault supplying through an adapter, say, where the event's
///    `caller` is the vault but a different contract holds the balance — fall
///    back to the edge with that exact amount, *provided there is exactly one*.
///
/// Both passes require uniqueness. A tie means two transfers fit the action
/// equally well, and the action contributes nothing rather than a guess.
fn match_action_edge(
    tvfg: &TVFG,
    assets: alloy_primitives::U256,
    mover: Option<Address>,
    sends: bool,
) -> Option<&crate::l2_ledger::tvfg::Edge> {
    let plain =
        |edge: &&crate::l2_ledger::tvfg::Edge| !edge.mint && !edge.burn && edge.amount == assets;

    if let Some(mover_node) = mover.and_then(|address| tvfg.by_address.get(&address).copied()) {
        let mut scoped = tvfg.edges.iter().filter(|edge| {
            plain(edge)
                && if sends {
                    edge.from == mover_node
                } else {
                    edge.to == mover_node
                }
        });
        if let Some(edge) = scoped.next() {
            if scoped.next().is_none() {
                return Some(edge);
            }
            return None;
        }
    }

    let mut any = tvfg.edges.iter().filter(plain);
    let edge = any.next()?;
    any.next().is_none().then_some(edge)
}

/// Fill in position quantities from decoded Aave V3 actions.
///
/// Aave needs its own pass for the same structural reason Morpho does, stated
/// in full on [`crate::aave`]: a lending motif is proven from its event and
/// usually carries no TVFG edges, so [`attach_quantities`] has nothing in the
/// delta's scope to sum. That is a property of the engine's scoping, not of
/// Aave — measured on the corpus, the generic path fires on 1 of 10 lending
/// deltas.
///
/// Where this differs from [`attach_morpho_quantities`] is the source of the
/// number. Morpho's events name no token, so that pass locates the matching
/// TVFG edge. Aave's events name both the reserve and the amount, so the
/// quantity is read from the event directly — which is not merely simpler but
/// more correct: an ETH supply routed through the WETH gateway produces ETH,
/// WETH *and* aToken edges, and choosing among them is a guess, while the
/// `Supply` event states exactly what Aave credited.
///
/// The venue is the emitting pool, so Core and Prime positions stay separate.
/// A transaction touching two pools on one side leaves the venue unset rather
/// than attributing the balance to whichever came first — the same refusal the
/// Morpho pass makes for two markets.
///
/// `LiquidationCall` contributes nothing: its actor is the liquidator while the
/// position belongs to the borrower.
pub fn attach_aave_quantities(
    deltas: &mut [PositionDelta],
    actions: &[crate::aave::AaveActionRef],
    chain_id: u64,
) {
    use crate::aave::AaveAction;
    use crate::l2_ledger::asset_lane_id;
    use crate::reconstruction::AssetId;
    use std::collections::{BTreeMap, BTreeSet};

    if actions.is_empty() {
        return;
    }

    let mut asset_totals: BTreeMap<LaneId, I256> = BTreeMap::new();
    let mut debt_totals: BTreeMap<LaneId, I256> = BTreeMap::new();
    let mut asset_venues: BTreeSet<alloy_primitives::B256> = BTreeSet::new();
    let mut debt_venues: BTreeSet<alloy_primitives::B256> = BTreeSet::new();

    for action in actions {
        if !action.action.moves_position() {
            continue;
        }
        let (side, positive) = match action.action {
            AaveAction::Supply => (PositionSide::Asset, true),
            AaveAction::Withdraw => (PositionSide::Asset, false),
            AaveAction::Borrow => (PositionSide::Debt, true),
            AaveAction::Repay => (PositionSide::Debt, false),
            AaveAction::LiquidationCall => continue,
        };

        // The position is denominated in the reserve, never in the aToken or
        // the variable-debt token the transfer edges would show.
        let lane = asset_lane_id(chain_id, &AssetId::Erc20(action.reserve));
        let Ok(magnitude) = I256::try_from(action.amount) else {
            // An amount past `I256::MAX` is not a real Aave balance; refuse it
            // rather than wrapping into a negative quantity.
            continue;
        };
        let signed = if positive { magnitude } else { -magnitude };

        let (totals, venues) = match side {
            PositionSide::Asset => (&mut asset_totals, &mut asset_venues),
            PositionSide::Debt => (&mut debt_totals, &mut debt_venues),
        };
        let entry = totals.entry(lane).or_insert(I256::ZERO);
        *entry = entry.saturating_add(signed);
        venues.insert(action.venue());
    }

    let single = |venues: &BTreeSet<alloy_primitives::B256>| {
        (venues.len() == 1).then(|| *venues.iter().next().expect("len checked"))
    };
    apply_totals(
        deltas,
        PositionSide::Asset,
        &asset_totals,
        single(&asset_venues),
    );
    apply_totals(
        deltas,
        PositionSide::Debt,
        &debt_totals,
        single(&debt_venues),
    );
}

/// Assign accumulated quantities, and the venue, to the delta on a given side.
///
/// **Quantity and venue are separate facts and are assigned separately.** Only
/// a typed protocol pass can know the venue — a Morpho market id or an Aave
/// pool — so the venue is set whenever exactly one delta of the side exists,
/// even if the generic edge path already supplied its quantity. Quantities, by
/// contrast, are only written into a delta that is still empty, so a protocol
/// pass never overwrites what the generic path established.
///
/// Conflating the two cost a real fixture: `lending/aave_v3_borrow` is the one
/// transaction in the corpus where the generic path *does* fire, and it left
/// the position venue-less — an Aave debt with no pool attached, which the
/// wallet ledger would key under `B256::ZERO` alongside every other venue-less
/// position.
///
/// When more than one delta of a side is present the totals are ambiguous
/// between them, so nothing is assigned.
fn apply_totals(
    deltas: &mut [PositionDelta],
    side: PositionSide,
    totals: &std::collections::BTreeMap<LaneId, I256>,
    venue: Option<alloy_primitives::B256>,
) {
    if totals.is_empty() {
        return;
    }
    let mut sided = deltas
        .iter_mut()
        .filter(|delta| position_side(delta.key.kind) == Some(side));
    let Some(target) = sided.next() else { return };
    if sided.next().is_some() {
        return;
    }

    if venue.is_some() && target.venue.is_none() {
        target.venue = venue;
    }
    if !target.asset_deltas.is_empty() || !target.debt_deltas.is_empty() {
        // Quantities already established upstream; leave them alone.
        return;
    }
    let entries: Vec<(LaneId, I256)> = totals
        .iter()
        .filter(|(_, quantity)| !quantity.is_zero())
        .map(|(asset, quantity)| (*asset, *quantity))
        .collect();
    match side {
        PositionSide::Asset => {
            target.asset_deltas = entries
                .into_iter()
                .map(|(asset, signed_quantity)| AssetDelta {
                    asset,
                    signed_quantity,
                })
                .collect();
        }
        PositionSide::Debt => {
            target.debt_deltas = entries
                .into_iter()
                .map(|(asset, signed_quantity)| DebtDelta {
                    asset,
                    signed_quantity,
                })
                .collect();
        }
    }
}

#[cfg(test)]
mod quantity_tests {
    use super::*;

    /// The sign convention is the subtle part of this module, and it rests on
    /// an engine detail that reads backwards: `input_edges` are edges the actor
    /// **sends**, not edges arriving at the actor. Getting it wrong would
    /// invert every position quantity while still producing plausible numbers,
    /// so it is pinned directly here as well as through the corpus.
    #[test]
    fn sends_add_to_the_asset_side_and_retire_debt() {
        // Deposit: the actor sends, and the position grows.
        assert_eq!(sign_for(MotifKind::LendingDeposit, true), 1);
        // Withdraw: the actor receives, and the position shrinks.
        assert_eq!(sign_for(MotifKind::LendingWithdraw, false), -1);
        // Borrow: the actor receives, and debt grows.
        assert_eq!(sign_for(MotifKind::Borrow, false), 1);
        // Repay: the actor sends, and debt shrinks.
        assert_eq!(sign_for(MotifKind::Repay, true), -1);
    }

    #[test]
    fn the_debt_side_is_signed_opposite_to_the_asset_side() {
        // Same direction of travel, opposite meaning: value leaving the actor
        // funds a position but extinguishes a debt.
        assert_eq!(sign_for(MotifKind::LendingDeposit, true), 1);
        assert_eq!(sign_for(MotifKind::Borrow, true), -1);
        assert_eq!(sign_for(MotifKind::LendingWithdraw, false), -1);
        assert_eq!(sign_for(MotifKind::Repay, false), 1);
    }

    #[test]
    fn position_sides_are_assigned_only_where_attributable() {
        assert_eq!(
            position_side(PositionKind::LendingPosition),
            Some(PositionSide::Asset)
        );
        assert_eq!(
            position_side(PositionKind::LpPosition),
            Some(PositionSide::Asset)
        );
        assert_eq!(
            position_side(PositionKind::DebtPosition),
            Some(PositionSide::Debt)
        );
        // A liquidation's actor is the liquidator while the position belongs to
        // the borrower, so attributing the liquidator's transfers here would be
        // precisely wrong. Same for flash-loan envelopes and NFT inventory.
        assert_eq!(position_side(PositionKind::Liquidation), None);
        assert_eq!(position_side(PositionKind::FlashLoanEnvelope), None);
        assert_eq!(position_side(PositionKind::NftInventory), None);
        assert_eq!(position_side(PositionKind::Unknown), None);
    }

    #[test]
    fn motifs_only_contribute_to_their_own_side() {
        assert!(motif_matches_side(
            MotifKind::LendingDeposit,
            PositionSide::Asset
        ));
        assert!(!motif_matches_side(
            MotifKind::LendingDeposit,
            PositionSide::Debt
        ));
        assert!(motif_matches_side(MotifKind::Borrow, PositionSide::Debt));
        assert!(!motif_matches_side(MotifKind::Borrow, PositionSide::Asset));
        // A swap moves no position at all.
        assert!(!motif_matches_side(
            MotifKind::ProtocolSwap,
            PositionSide::Asset
        ));
        assert!(!motif_matches_side(
            MotifKind::ProtocolSwap,
            PositionSide::Debt
        ));
    }

    fn empty_tvfg() -> TVFG {
        TVFG {
            nodes: Default::default(),
            edges: Vec::new(),
            by_address: Default::default(),
            by_movement: Default::default(),
            mint_source: Default::default(),
            burn_sink: Default::default(),
            total_minted: Default::default(),
            total_burned: Default::default(),
            builder_version: 0,
        }
    }

    #[test]
    fn empty_action_lists_leave_deltas_untouched() {
        let mut deltas = vec![PositionDelta {
            subject: None,
            key: PositionKey {
                scope_id: 0,
                kind: PositionKind::LendingPosition,
                source: PositionSource::Intent(0),
            },
            effect: PositionEffect::Open,
            asset_deltas: Vec::new(),
            debt_deltas: Vec::new(),
            venue: None,
            evidence: Vec::new(),
        }];
        attach_morpho_quantities(&mut deltas, &[], &empty_tvfg());
        assert!(deltas[0].asset_deltas.is_empty());
        assert!(deltas[0].debt_deltas.is_empty());
    }
}
