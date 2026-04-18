use crate::economic_state::EconomicState;
use crate::semantic::SemanticStrategy;

#[derive(Clone, Debug, PartialEq)]
pub struct EconomicStateDerivation {
    pub strategy: Option<SemanticStrategy>,
    pub confidence: f64,
    pub reason_codes: Vec<String>,
}

pub fn derive_from_economic_state(state: &EconomicState) -> EconomicStateDerivation {
    let c = &state.closure;
    let mut reason_codes = Vec::new();
    let liquidation_like = c.burn_from_non_initiator
        && c.exchange_count >= 1
        && c.liquidation_asset_linked_to_actor
        && (!c.non_initiator_burn_asset_used_in_exchange || c.has_three_asset_exchange);
    let lp_removal_like = c.has_burn
        && c.positive_asset_count >= 2
        && !liquidation_like
        && (!c.burn_from_non_initiator || c.non_initiator_burn_asset_used_in_exchange);
    let lp_provision_like = c.has_mint
        && c.negative_asset_count >= 2
        && !c.burn_from_non_initiator;

    let strategy = if liquidation_like {
        reason_codes.push("state_liquidation_non_initiator_burn_linked".to_string());
        Some(SemanticStrategy::Liquidation)
    } else if lp_removal_like {
        reason_codes.push("state_lp_removal_multi_asset_inflow".to_string());
        Some(SemanticStrategy::LiquidityRemoval)
    } else if lp_provision_like {
        reason_codes.push("state_lp_provision_multi_asset_outflow".to_string());
        Some(SemanticStrategy::LiquidityProvision)
    } else if c.exchange_count >= 1 && c.has_positive && c.has_negative {
        if c.exchange_count >= 2 && c.positive_asset_count == 1 && c.negative_asset_count == 1 {
            reason_codes.push("state_cycle_like_exchange".to_string());
            Some(SemanticStrategy::Arbitrage)
        } else {
            reason_codes.push("state_cross_asset_exchange".to_string());
            Some(SemanticStrategy::SpotTrade)
        }
    } else if c.has_mint && c.has_burn && c.has_positive && c.has_negative {
        reason_codes.push("state_mint_burn_with_exchange".to_string());
        Some(SemanticStrategy::FlashLoanArbitrage)
    } else if c.has_mint && c.has_negative {
        reason_codes.push("state_supply_expansion".to_string());
        Some(SemanticStrategy::Borrow)
    } else if c.has_burn && c.has_positive {
        reason_codes.push("state_supply_contraction".to_string());
        Some(SemanticStrategy::Repay)
    } else if c.has_negative && !c.has_positive {
        reason_codes.push("state_one_sided_outflow".to_string());
        Some(SemanticStrategy::OneSidedOutflow)
    } else {
        reason_codes.push("state_no_clear_pattern".to_string());
        None
    };

    let mut confidence = state.actor.confidence;
    if strategy.is_none() {
        confidence = (confidence - 0.25).max(0.1);
    }
    if liquidation_like {
        confidence = (confidence + 0.12).min(0.99);
    } else if c.exchange_count >= 2 && c.has_positive && c.has_negative {
        confidence = (confidence + 0.1).min(0.98);
    }

    EconomicStateDerivation {
        strategy,
        confidence,
        reason_codes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economic_state::{
        ActorAttribution, EconomicClosure, EconomicEvidence, EconomicState, NetDeltaVector,
    };
    use ahash::AHashMap;
    use alloy_primitives::Address;

    #[test]
    fn derive_swap_from_cross_asset_exchange_shape() {
        let state = EconomicState {
            actor: ActorAttribution {
                primary: Address::ZERO,
                alternatives: vec![],
                confidence: 0.8,
            },
            net_deltas: NetDeltaVector {
                by_asset: AHashMap::new(),
            },
            closure: EconomicClosure {
                has_positive: true,
                has_negative: true,
                positive_asset_count: 1,
                negative_asset_count: 1,
                exchange_count: 1,
                has_mint: false,
                has_burn: false,
                burn_from_initiator: false,
                burn_from_non_initiator: false,
                liquidation_asset_linked_to_actor: false,
                non_initiator_burn_asset_used_in_exchange: false,
                has_three_asset_exchange: false,
            },
            evidence: EconomicEvidence { reasons: vec![] },
        };
        let d = derive_from_economic_state(&state);
        assert_eq!(d.strategy, Some(crate::SemanticStrategy::SpotTrade));
    }

    #[test]
    fn derives_liquidation_not_lp_removal_when_non_initiator_burn_unlinked_to_exchange_assets() {
        let state = EconomicState {
            actor: ActorAttribution {
                primary: Address::ZERO,
                alternatives: vec![],
                confidence: 0.8,
            },
            net_deltas: NetDeltaVector {
                by_asset: AHashMap::new(),
            },
            closure: EconomicClosure {
                has_positive: true,
                has_negative: true,
                positive_asset_count: 1,
                negative_asset_count: 1,
                exchange_count: 1,
                has_mint: false,
                has_burn: true,
                burn_from_initiator: false,
                burn_from_non_initiator: true,
                liquidation_asset_linked_to_actor: true,
                non_initiator_burn_asset_used_in_exchange: false,
                has_three_asset_exchange: false,
            },
            evidence: EconomicEvidence { reasons: vec![] },
        };
        let d = derive_from_economic_state(&state);
        assert_eq!(d.strategy, Some(crate::SemanticStrategy::Liquidation));
    }

    #[test]
    fn derives_lp_removal_for_multi_asset_inflow_burn_without_liquidation_link() {
        let state = EconomicState {
            actor: ActorAttribution {
                primary: Address::ZERO,
                alternatives: vec![],
                confidence: 0.8,
            },
            net_deltas: NetDeltaVector {
                by_asset: AHashMap::new(),
            },
            closure: EconomicClosure {
                has_positive: true,
                has_negative: false,
                positive_asset_count: 2,
                negative_asset_count: 0,
                exchange_count: 0,
                has_mint: false,
                has_burn: true,
                burn_from_initiator: true,
                burn_from_non_initiator: false,
                liquidation_asset_linked_to_actor: false,
                non_initiator_burn_asset_used_in_exchange: false,
                has_three_asset_exchange: false,
            },
            evidence: EconomicEvidence { reasons: vec![] },
        };
        let d = derive_from_economic_state(&state);
        assert_eq!(d.strategy, Some(crate::SemanticStrategy::LiquidityRemoval));
    }
}
