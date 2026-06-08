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
use crate::l6_economic::position_delta::position_deltas_from_intents;
use crate::l6_economic::refusal::{EconomicRefusal, EconomicRefusalReason};
use crate::l6_economic::structural_profit::extract_structural_profit;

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
        let inventory_deltas = extract_inventory_deltas(tvfg);
        let position_deltas = position_deltas_from_intents(intents);
        let structural_profit =
            extract_structural_profit(tvfg, &structure.primitives, &meaning.motifs);

        // FM-6: realized PnL for a self-closing (atomic / flash-funded) arbitrage
        // is fully deterministic from the closed-cycle surplus — no future
        // on-chain state is required. Emit it (token-native) instead of refusing
        // whenever the intent is an arbitrage kind and a structural profit exists.
        let realized_pnl = realized_pnl_for_atomic_arbitrage(intents, &structural_profit);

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
    if !is_atomic_arbitrage || structural_profit.is_empty() {
        return Vec::new();
    }

    // The actor whose realized PnL we report. Without an attributable actor we
    // cannot separate the operator's surplus from pool/counterparty deltas, so
    // we decline rather than overstate.
    let Some(actor) = intents.iter().find_map(|intent| intent.actor) else {
        return Vec::new();
    };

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

    grouped
        .into_iter()
        .map(|(profit_asset, (gross_amount, primitive_ids))| RealizedPnl {
            beneficiary: actor,
            profit_asset,
            gross_amount,
            basis: RealizedPnlBasis::AtomicClosedCycle,
            primitive_ids,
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
        let profits = vec![
            profit(actor, weth, 1_880),
            profit(pool, usdt, 124_809_966),
        ];
        let intents = vec![intent(IntentKind::Arbitrage, Some(actor))];

        let realized = realized_pnl_for_atomic_arbitrage(&intents, &profits);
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

        let realized = realized_pnl_for_atomic_arbitrage(&intents, &profits);
        assert_eq!(realized.len(), 1);
        assert_eq!(realized[0].gross_amount, U256::from(1_500u64));
    }

    #[test]
    fn realized_pnl_declines_for_non_arbitrage_intents() {
        let actor = Address::repeat_byte(0x11);
        let weth = B256::repeat_byte(0xaa);
        let profits = vec![profit(actor, weth, 1_000)];
        let intents = vec![intent(IntentKind::Swap, Some(actor))];

        assert!(realized_pnl_for_atomic_arbitrage(&intents, &profits).is_empty());
    }

    #[test]
    fn realized_pnl_declines_without_attributable_actor() {
        let weth = B256::repeat_byte(0xaa);
        let profits = vec![profit(Address::repeat_byte(0x22), weth, 1_000)];
        let intents = vec![intent(IntentKind::Arbitrage, None)];

        assert!(realized_pnl_for_atomic_arbitrage(&intents, &profits).is_empty());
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
) -> (Vec<crate::l6_economic::outcome::PricedDelta>, Vec<EconomicRefusal>) {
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
