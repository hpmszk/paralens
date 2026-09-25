//! Pure L6 outcome builder.

use alloy_primitives::U256;

use crate::l2_ledger::tvfg::TVFG;
use crate::l3_structure::L3Structure;
use crate::l4_meaning::L4Meaning;
use crate::l5_composition::Intent;
use crate::l6_economic::delta::extract_inventory_deltas;
use crate::l6_economic::outcome::{
    AccountingClaimKind, EconomicCost, PinnedSnapshotValuator, TransactionEconomicOutcome,
    TransactionOutcomeKind, TransactionValuator,
};
use crate::l6_economic::policy::{EconomicPolicy, PricePolicy, PriceSnapshot};
use crate::l6_economic::position_delta::{
    attach_aave_quantities, attach_morpho_quantities, attach_quantities,
    position_deltas_from_intents,
};
use crate::l6_economic::refusal::{EconomicRefusal, EconomicRefusalReason};
use crate::l6_economic::structural_profit::extract_structural_profit;

/// Typed protocol actions decoded before L6, plus the chain they were decoded
/// on.
///
/// L6 needs these because the generic edge path rarely recovers lending
/// quantities — see [`EconomicOutcomeBuilder::build_with_actions`] for the
/// measured figure. Adding a protocol means adding a field here and a pass in
/// `position_delta`, not another `build_with_*` method.
#[derive(Debug, Clone, Default)]
pub struct ProtocolActions<'a> {
    pub morpho: &'a [crate::morpho::MorphoActionRef],
    pub aave: &'a [crate::aave::AaveActionRef],
    /// Needed to derive an asset lane from a reserve address; Aave's events
    /// name the token but the TVFG lane is chain-scoped.
    pub chain_id: u64,
}

#[derive(Debug, Clone)]
pub struct EconomicOutcomeBuilder {
    pub policy: EconomicPolicy,
    pub price_snapshot: Option<PriceSnapshot>,
    pub costs: Vec<EconomicCost>,
}

impl Default for EconomicOutcomeBuilder {
    fn default() -> Self {
        Self {
            policy: EconomicPolicy::default(),
            price_snapshot: None,
            costs: Vec::new(),
        }
    }
}

impl EconomicOutcomeBuilder {
    #[must_use]
    pub fn new(policy: EconomicPolicy) -> Self {
        Self {
            policy,
            price_snapshot: None,
            costs: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_price_snapshot(mut self, price_snapshot: PriceSnapshot) -> Self {
        self.price_snapshot = Some(price_snapshot);
        self
    }

    #[must_use]
    pub fn with_costs(mut self, costs: Vec<EconomicCost>) -> Self {
        self.costs = costs;
        self
    }

    #[must_use]
    pub fn build(
        &self,
        tvfg: &TVFG,
        structure: &L3Structure,
        meaning: &L4Meaning,
        intents: &[Intent],
    ) -> TransactionEconomicOutcome {
        self.build_with_actions(
            tvfg,
            structure,
            meaning,
            intents,
            &ProtocolActions::default(),
        )
    }

    /// As [`Self::build`], but resolving Morpho position quantities from decoded
    /// actions.
    #[must_use]
    pub fn build_with_morpho(
        &self,
        tvfg: &TVFG,
        structure: &L3Structure,
        meaning: &L4Meaning,
        intents: &[Intent],
        morpho_actions: &[crate::morpho::MorphoActionRef],
    ) -> TransactionEconomicOutcome {
        self.build_with_actions(
            tvfg,
            structure,
            meaning,
            intents,
            &ProtocolActions {
                morpho: morpho_actions,
                ..ProtocolActions::default()
            },
        )
    }

    /// As [`Self::build`], but resolving position quantities from typed
    /// protocol actions decoded before L6.
    ///
    /// Both protocol passes exist for the same structural reason, and it is
    /// worth being precise about it because the generic path's name suggests
    /// otherwise: a lending motif is proven from its protocol event, which
    /// usually lands in a scope of its own, while the value moves in sibling
    /// `LinearTransfer` motifs elsewhere. [`attach_quantities`] sums edges on
    /// motifs *in the delta's own scope*, so in that common case it has nothing
    /// to add.
    ///
    /// Measured on the corpus, it contributes on **1 of 10** lending deltas. It
    /// runs first, is correct where it fires, and never overwrites — but the
    /// typed passes are what make lending quantities work.
    #[must_use]
    pub fn build_with_actions(
        &self,
        tvfg: &TVFG,
        structure: &L3Structure,
        meaning: &L4Meaning,
        intents: &[Intent],
        actions: &ProtocolActions<'_>,
    ) -> TransactionEconomicOutcome {
        let inventory_deltas = extract_inventory_deltas(tvfg);
        let mut position_deltas = position_deltas_from_intents(intents);
        // Runs first and only fills empty deltas, so a protocol pass never
        // overwrites it. See the note above for why it is currently a no-op on
        // every lending path.
        attach_quantities(&mut position_deltas, &meaning.motifs, tvfg);
        attach_morpho_quantities(&mut position_deltas, actions.morpho, tvfg);
        attach_aave_quantities(&mut position_deltas, actions.aave, actions.chain_id);
        mark_full_lending_exits(&mut position_deltas, intents, &structure.non_value_events);
        let structural_profit =
            extract_structural_profit(tvfg, &structure.primitives, &meaning.motifs);

        // FM-6: realized PnL for a self-closing (atomic / flash-funded) arbitrage
        // is fully deterministic from the closed-cycle surplus — no future
        // on-chain state is required. Emit it (token-native) instead of refusing
        // whenever the intent is an arbitrage kind and a structural profit exists.
        let realized_pnl =
            realized_pnl_for_atomic_arbitrage(intents, &structural_profit, &inventory_deltas);

        // Only `RealizedPnl` is conditionally supported; `UnrealizedPnl` always
        // requires multi-transaction state.
        let mut unsupported_accounting_claims = Vec::with_capacity(2);
        if realized_pnl.is_empty() {
            unsupported_accounting_claims.push(AccountingClaimKind::RealizedPnl);
        }
        unsupported_accounting_claims.push(AccountingClaimKind::UnrealizedPnl);

        let mut refusals: Vec<EconomicRefusal> = unsupported_accounting_claims
            .iter()
            .map(|claim| match claim {
                AccountingClaimKind::RealizedPnl => EconomicRefusal::realized_pnl_requires_state(),
                AccountingClaimKind::UnrealizedPnl => {
                    EconomicRefusal::unrealized_pnl_requires_state()
                }
            })
            .collect();

        let (priced_deltas, price_refusals) = price_inventory_deltas_if_requested(
            &self.policy,
            self.price_snapshot.as_ref(),
            &inventory_deltas,
        );
        refusals.extend(price_refusals);

        let kind = if inventory_deltas.is_empty()
            && position_deltas.is_empty()
            && structural_profit.is_empty()
        {
            if self.costs.is_empty() {
                TransactionOutcomeKind::NonEconomic
            } else {
                TransactionOutcomeKind::GasOnly
            }
        } else {
            TransactionOutcomeKind::ValueAndPositionDeltas
        };

        let subject = intents
            .iter()
            .find_map(|intent| intent.actor)
            .or_else(|| inventory_deltas.first().map(|delta| delta.subject));

        TransactionEconomicOutcome {
            kind,
            subject,
            inventory_deltas,
            position_deltas,
            structural_profit,
            costs: self.costs.clone(),
            priced_deltas,
            realized_pnl,
            unsupported_accounting_claims,
            refusals,
            policy: self.policy.clone(),
        }
    }
}

/// Distinguish a full lending-position exit from a partial withdrawal (Bug
/// Class 7). Aave V3 emits `ReserveUsedAsCollateralDisabled(reserve, user)` only
/// when a withdrawal drains the reserve balance to zero — a full exit. When that
/// event is present, upgrade the lending-withdraw position effect from `Decrease`
/// (partial) to the existing `Close` (fully-closed position) vocabulary. Partial
/// withdrawals emit no such event and stay `Decrease`.
///
/// Conservative: only fires when there is exactly one such event and exactly one
/// lending-withdraw position delta, so a multi-asset withdrawal cannot mis-flag
/// an unrelated reserve as fully exited.
fn mark_full_lending_exits(
    position_deltas: &mut [crate::l6_economic::position_delta::PositionDelta],
    intents: &[Intent],
    non_value_events: &[crate::l1_evidence::OpaqueNonValueEvent],
) {
    use crate::l5_composition::IntentKind;
    use crate::l6_economic::position_delta::{PositionEffect, PositionKind, PositionSource};

    // keccak256("ReserveUsedAsCollateralDisabled(address,address)")
    const RESERVE_USED_AS_COLLATERAL_DISABLED: [u8; 32] = [
        0x44, 0xc5, 0x8d, 0x81, 0x36, 0x5b, 0x66, 0xdd, 0x4b, 0x1a, 0x7f, 0x36, 0xc2, 0x5a, 0xa9,
        0x7b, 0x8c, 0x71, 0xc3, 0x61, 0xee, 0x49, 0x37, 0xad, 0xc1, 0xa0, 0x00, 0x00, 0x22, 0x7d,
        0xb5, 0xdd,
    ];

    let disabled_events = non_value_events
        .iter()
        .filter(|event| {
            event
                .topic0
                .is_some_and(|topic0| topic0.as_slice() == RESERVE_USED_AS_COLLATERAL_DISABLED)
        })
        .count();
    if disabled_events != 1 {
        return;
    }

    let is_lending_withdraw = |source: PositionSource| -> bool {
        let PositionSource::Intent(intent_id) = source else {
            return false;
        };
        intents
            .iter()
            .any(|intent| intent.id == intent_id && intent.kind == IntentKind::LendingWithdraw)
    };

    let mut withdraw_deltas = position_deltas.iter_mut().filter(|delta| {
        delta.effect == PositionEffect::Decrease
            && delta.key.kind == PositionKind::LendingPosition
            && is_lending_withdraw(delta.key.source)
    });
    let Some(delta) = withdraw_deltas.next() else {
        return;
    };
    if withdraw_deltas.next().is_some() {
        return; // more than one withdraw: cannot attribute the full-exit event
    }
    delta.effect = PositionEffect::Close;
}

/// Aggregate the closed-cycle structural profit into token-native realized PnL,
/// but only when an intent labels the transaction as a self-closing arbitrage.
///
/// Realized PnL is the *actor's* economic result, so we attribute only the
/// surplus retained by the intent actor. `extract_structural_profit` reports a
/// surplus for every positive node delta in the closed cycle (pools and
/// counterparties included); summing all of those would wildly overstate the
/// actor's profit, so the actor filter is essential for correctness.
fn realized_pnl_for_atomic_arbitrage(
    intents: &[Intent],
    structural_profit: &[crate::l6_economic::structural_profit::StructuralProfit],
    inventory_deltas: &[crate::l6_economic::delta::InventoryDelta],
) -> Vec<crate::l6_economic::outcome::RealizedPnl> {
    use crate::l5_composition::IntentKind;
    use crate::l6_economic::outcome::{RealizedPnl, RealizedPnlBasis};
    use std::collections::BTreeMap;

    let is_atomic_arbitrage = intents.iter().any(|intent| {
        matches!(
            intent.kind,
            IntentKind::Arbitrage
                | IntentKind::AtomicArbitrage
                | IntentKind::FlashFundedArbitrage
                | IntentKind::LiquidationArbitrage
        )
    });
    if !is_atomic_arbitrage {
        return Vec::new();
    }

    // The actor whose realized PnL we report. Without an attributable actor we
    // cannot separate the operator's surplus from pool/counterparty deltas, so
    // we decline rather than overstate.
    let Some(actor) = intents.iter().find_map(|intent| intent.actor) else {
        return Vec::new();
    };

    // Primary basis: a structural closed cycle (single L3 `ProfitableClosedCycle`).
    // Sum the actor's surplus per lane; a single arb may close in >1 asset.
    let mut grouped: BTreeMap<
        crate::l2_ledger::tvfg::LaneId,
        (U256, Vec<crate::l3_structure::StructuralPrimitiveId>),
    > = BTreeMap::new();
    for profit in structural_profit
        .iter()
        .filter(|profit| profit.beneficiary == actor)
    {
        let entry = grouped
            .entry(profit.asset)
            .or_insert_with(|| (U256::ZERO, Vec::new()));
        entry.0 = entry.0.saturating_add(profit.amount);
        entry.1.push(profit.primitive_id);
    }
    if !grouped.is_empty() {
        return grouped
            .into_iter()
            .map(
                |(profit_asset, (gross_amount, primitive_ids))| RealizedPnl {
                    beneficiary: actor,
                    profit_asset,
                    gross_amount,
                    basis: RealizedPnlBasis::AtomicClosedCycle,
                    primitive_ids,
                },
            )
            .collect();
    }

    // Fallback basis: a profit-only arbitrage whose closed cycle is fragmented
    // across several L3 primitives (multi-leg / flash-swap arbs), so no single
    // `ProfitableClosedCycle` surplus exists. The actor's net **inventory** is
    // nonetheless realized PnL *iff* it is profit-only — value gained with zero
    // net outflow means zero capital was left at risk, so the surplus is fully
    // realized in-transaction. A single negative lane means a directional
    // position remains open, so we decline (no overstatement).
    realized_pnl_from_profit_only_inventory(actor, inventory_deltas)
}

/// Build realized PnL from an actor's net inventory deltas when, and only when,
/// the actor's whole-transaction position is profit-only (no net outflow in any
/// lane). Each net-positive lane is a realized surplus. Returns empty if any
/// lane is negative (an open directional position) or nothing was gained.
fn realized_pnl_from_profit_only_inventory(
    actor: alloy_primitives::Address,
    inventory_deltas: &[crate::l6_economic::delta::InventoryDelta],
) -> Vec<crate::l6_economic::outcome::RealizedPnl> {
    use crate::l6_economic::delta::InventoryDirection;
    use crate::l6_economic::outcome::{RealizedPnl, RealizedPnlBasis};

    let actor_deltas = || inventory_deltas.iter().filter(|d| d.subject == actor);
    let has_outflow = actor_deltas().any(|d| d.direction == InventoryDirection::Outflow);
    if has_outflow {
        return Vec::new();
    }
    actor_deltas()
        .filter(|d| d.direction == InventoryDirection::Inflow)
        .map(|d| RealizedPnl {
            beneficiary: actor,
            profit_asset: d.asset,
            gross_amount: d.quantity,
            basis: RealizedPnlBasis::AtomicClosedCycle,
            primitive_ids: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod realized_pnl_tests {
    use super::*;
    use crate::l4_meaning::ClaimConfidence;
    use crate::l5_composition::{IntentKind, IntentProvenance, IntentStatus};
    use crate::l6_economic::outcome::RealizedPnlBasis;
    use crate::l6_economic::structural_profit::StructuralProfit;
    use alloy_primitives::{Address, B256};

    fn intent(kind: IntentKind, actor: Option<Address>) -> Intent {
        Intent {
            id: 0,
            kind,
            status: IntentStatus::Proven,
            confidence: ClaimConfidence::High,
            primary_motifs: Vec::new(),
            secondary_motifs: Vec::new(),
            actor,
            scope_id: 0,
            provenance: IntentProvenance {
                grammar_version: 1,
                classifier_version: 1,
                matched_rule: None,
                rule_version: None,
                structural_proof: true,
            },
        }
    }

    fn profit(beneficiary: Address, asset: B256, amount: u64) -> StructuralProfit {
        StructuralProfit {
            beneficiary,
            asset,
            amount: U256::from(amount),
            primitive_id: 0,
            motif_id: None,
            evidence: Vec::new(),
        }
    }

    #[test]
    fn realized_pnl_attributes_only_the_actor_surplus() {
        let actor = Address::repeat_byte(0x11);
        let pool = Address::repeat_byte(0x22);
        let weth = B256::repeat_byte(0xaa);
        let usdt = B256::repeat_byte(0xbb);

        // The cycle reports surplus for the actor AND for a pool/counterparty;
        // only the actor's surplus is realized PnL (regression for over-counting).
        let profits = vec![profit(actor, weth, 1_880), profit(pool, usdt, 124_809_966)];
        let intents = vec![intent(IntentKind::Arbitrage, Some(actor))];

        let realized = realized_pnl_for_atomic_arbitrage(&intents, &profits, &[]);
        assert_eq!(realized.len(), 1);
        assert_eq!(realized[0].beneficiary, actor);
        assert_eq!(realized[0].profit_asset, weth);
        assert_eq!(realized[0].gross_amount, U256::from(1_880u64));
        assert_eq!(realized[0].basis, RealizedPnlBasis::AtomicClosedCycle);
    }

    #[test]
    fn realized_pnl_sums_actor_surplus_across_lanes() {
        let actor = Address::repeat_byte(0x11);
        let weth = B256::repeat_byte(0xaa);
        let profits = vec![profit(actor, weth, 1_000), profit(actor, weth, 500)];
        let intents = vec![intent(IntentKind::FlashFundedArbitrage, Some(actor))];

        let realized = realized_pnl_for_atomic_arbitrage(&intents, &profits, &[]);
        assert_eq!(realized.len(), 1);
        assert_eq!(realized[0].gross_amount, U256::from(1_500u64));
    }

    #[test]
    fn realized_pnl_declines_for_non_arbitrage_intents() {
        let actor = Address::repeat_byte(0x11);
        let weth = B256::repeat_byte(0xaa);
        let profits = vec![profit(actor, weth, 1_000)];
        let intents = vec![intent(IntentKind::Swap, Some(actor))];

        assert!(realized_pnl_for_atomic_arbitrage(&intents, &profits, &[]).is_empty());
    }

    #[test]
    fn realized_pnl_declines_without_attributable_actor() {
        let weth = B256::repeat_byte(0xaa);
        let profits = vec![profit(Address::repeat_byte(0x22), weth, 1_000)];
        let intents = vec![intent(IntentKind::Arbitrage, None)];

        assert!(realized_pnl_for_atomic_arbitrage(&intents, &profits, &[]).is_empty());
    }

    fn inv(
        subject: Address,
        asset: B256,
        signed: i64,
    ) -> crate::l6_economic::delta::InventoryDelta {
        use crate::l2_ledger::tvfg::AssetKind;
        use crate::l6_economic::delta::InventoryDirection;
        use alloy_primitives::I256;
        let signed_quantity = I256::try_from(signed).unwrap();
        crate::l6_economic::delta::InventoryDelta {
            subject,
            node_id: 0,
            scope_id: None,
            asset,
            asset_kind: AssetKind::Erc20,
            quantity: signed_quantity.unsigned_abs(),
            signed_quantity,
            direction: if signed >= 0 {
                InventoryDirection::Inflow
            } else {
                InventoryDirection::Outflow
            },
            edge_ids: Vec::new(),
            evidence: Vec::new(),
        }
    }

    #[test]
    fn realized_pnl_falls_back_to_profit_only_inventory() {
        // Fragmented arbitrage: no structural closed-cycle surplus, but the
        // actor's net inventory is profit-only → realized PnL from the deltas.
        let actor = Address::repeat_byte(0x11);
        let weth = B256::repeat_byte(0xaa);
        let intents = vec![intent(IntentKind::Arbitrage, Some(actor))];
        let deltas = vec![
            inv(actor, weth, 333),
            inv(Address::repeat_byte(0x22), weth, -333),
        ];

        let realized = realized_pnl_for_atomic_arbitrage(&intents, &[], &deltas);
        assert_eq!(realized.len(), 1);
        assert_eq!(realized[0].beneficiary, actor);
        assert_eq!(realized[0].profit_asset, weth);
        assert_eq!(realized[0].gross_amount, U256::from(333u64));
        assert_eq!(realized[0].basis, RealizedPnlBasis::AtomicClosedCycle);
    }

    #[test]
    fn realized_pnl_fallback_declines_when_actor_has_outflow() {
        // A directional position (a negative actor lane) is not realized PnL.
        let actor = Address::repeat_byte(0x11);
        let weth = B256::repeat_byte(0xaa);
        let usdc = B256::repeat_byte(0xbb);
        let intents = vec![intent(IntentKind::Arbitrage, Some(actor))];
        let deltas = vec![inv(actor, usdc, 100), inv(actor, weth, -50)];

        assert!(realized_pnl_for_atomic_arbitrage(&intents, &[], &deltas).is_empty());
    }
}

#[must_use]
pub fn build_transaction_economic_outcome(
    tvfg: &TVFG,
    structure: &L3Structure,
    meaning: &L4Meaning,
    intents: &[Intent],
    policy: EconomicPolicy,
    price_snapshot: Option<PriceSnapshot>,
) -> TransactionEconomicOutcome {
    let mut builder = EconomicOutcomeBuilder::new(policy);
    if let Some(price_snapshot) = price_snapshot {
        builder = builder.with_price_snapshot(price_snapshot);
    }
    builder.build(tvfg, structure, meaning, intents)
}

fn price_inventory_deltas_if_requested(
    policy: &EconomicPolicy,
    price_snapshot: Option<&PriceSnapshot>,
    inventory_deltas: &[crate::l6_economic::delta::InventoryDelta],
) -> (
    Vec<crate::l6_economic::outcome::PricedDelta>,
    Vec<EconomicRefusal>,
) {
    match &policy.price_policy {
        PricePolicy::TokenDeltaOnly => (Vec::new(), Vec::new()),
        PricePolicy::PinnedSnapshot {
            snapshot_id,
            quote_asset: _,
        } => {
            let Some(snapshot) = price_snapshot else {
                return (
                    Vec::new(),
                    vec![EconomicRefusal {
                        reason: EconomicRefusalReason::PricePolicyConflict,
                        asset: None,
                        details: Some("price policy requires a pinned snapshot".into()),
                    }],
                );
            };
            if snapshot.snapshot_id != *snapshot_id {
                return (
                    Vec::new(),
                    vec![EconomicRefusal {
                        reason: EconomicRefusalReason::PricePolicyConflict,
                        asset: None,
                        details: Some("pinned snapshot id does not match price policy".into()),
                    }],
                );
            }
            PinnedSnapshotValuator.price_inventory_deltas(inventory_deltas, snapshot)
        }
    }
}
