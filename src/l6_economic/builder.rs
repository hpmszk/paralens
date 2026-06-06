//! Pure L6 outcome builder.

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
        let unsupported_accounting_claims = vec![
            AccountingClaimKind::RealizedPnl,
            AccountingClaimKind::UnrealizedPnl,
        ];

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
            unsupported_accounting_claims,
            refusals,
            policy: self.policy.clone(),
        }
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
