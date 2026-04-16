use alloy_primitives::{Address, I256, U256};
use paralens::engine::{AssetId, ExecutionOutcome};
use paralens::pnl::derived::compute_derived;
use paralens::pnl::types::{AssetPnL, PriceSource, TransactionPnL, ValuationConfidence, ValuationMethod};
use paralens::registry::{ProtocolCategory, ProtocolId, ProtocolInfo, ProtocolRegistry};
use paralens::{
    build_decision_view, CapitalModel, CapitalSourceKind, ClassificationConfidence, CompositeComplexity,
    DebtLifecycle, DecisionCalibrationConfig, EconomicMeta, EconomicNarrative,
    EconomicSummary, ExecutionGraphMetadata, FundingStrategy, GasAccounting, LiquidityInteraction,
    MarketInteraction, NarrativeSupplyEffect, PrimitiveKind, ProtocolIntelligence, SemanticClassification,
    StrategyClassification, StrategyDimensions, StrategyResult, StructuralRegime, SupplyEffect, TopologyKind,
    TransactionClass,
};

fn tx_class_economic(semantic: &SemanticClassification) -> TransactionClass {
    TransactionClass::EconomicStrategy(semantic.structural_profile.clone())
}

struct FixtureRegistry {
    by_address: std::collections::HashMap<Address, ProtocolInfo>,
}

impl FixtureRegistry {
    fn new(entries: Vec<(Address, ProtocolCategory, &str)>) -> Self {
        let mut by_address = std::collections::HashMap::new();
        for (address, category, name) in entries {
            by_address.insert(
                address,
                ProtocolInfo {
                    id: ProtocolId(format!("{}_id", name.to_lowercase())),
                    name: name.to_string(),
                    category,
                    contract_label: None,
                },
            );
        }
        Self { by_address }
    }
}

impl ProtocolRegistry for FixtureRegistry {
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo> {
        self.by_address.get(contract).cloned()
    }
}

fn dummy_intent_from_strategy(strategy: Option<paralens::SemanticStrategy>) -> (paralens::Intent, f64) {
    use paralens::SemanticStrategy;
    match strategy {
        None => (paralens::Intent::Unknown, 0.7),
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage) => {
            (paralens::Intent::Extract, 0.95)
        }
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation) => {
            (paralens::Intent::Extract, 0.95)
        }
        Some(SemanticStrategy::FlashLoanLeverage | SemanticStrategy::LeverageLoop) => {
            (paralens::Intent::ManagePosition, 0.95)
        }
        Some(SemanticStrategy::SpotTrade | SemanticStrategy::Wrap | SemanticStrategy::Unwrap) => {
            (paralens::Intent::Swap, 0.95)
        }
        Some(SemanticStrategy::LiquidityProvision) => (paralens::Intent::ProvideLiquidity, 0.95),
        Some(SemanticStrategy::LiquidityRemoval) => (paralens::Intent::WithdrawLiquidity, 0.95),
        Some(SemanticStrategy::Borrow) => (paralens::Intent::Borrow, 0.95),
        Some(SemanticStrategy::Repay) => (paralens::Intent::Repay, 0.95),
        Some(SemanticStrategy::OneSidedOutflow) => (paralens::Intent::Transfer, 0.95),
    }
}

fn dummy_semantic(strategy: Option<paralens::SemanticStrategy>) -> SemanticClassification {
    let (intent, intent_confidence) = dummy_intent_from_strategy(strategy);
    SemanticClassification {
        primitive: PrimitiveKind::SingleAssetOutflow,
        initiator: Address::from([0x11; 20]),
        effective_initiator: Address::from([0x11; 20]),
        user_boundary_address: Address::from([0x11; 20]),
        user_boundary_confidence: 1.0,
        user_boundary_derivation: paralens::UserBoundaryDerivationKind::SignerIsActor,
        semantic_strategy: strategy,
        structural_profile: StrategyClassification {
            topology: TopologyKind::PureTransfer,
            outcome: paralens::OutcomeKind::Neutral,
            supply: SupplyEffect::None,
            regime: StructuralRegime::TransferOnly,
        },
        execution_graph: ExecutionGraphMetadata {
            component_count: 1,
            largest_component_size: 1,
            has_cycle: false,
            relay_like_addresses: vec![],
        },
        strategy_result: StrategyResult {
            label: strategy,
            primary: None,
            activated: vec![],
            all_scores: vec![],
            evidence_breakdown: vec![],
            composite: false,
            composite_complexity: CompositeComplexity::None,
            hybrid: false,
            ambiguous: false,
            confidence: ClassificationConfidence::High,
            ambiguity_reasons: vec![],
        },
        decision_confidence: ClassificationConfidence::High,
        decision_ambiguous: false,
        decision_ambiguity_reasons: vec![],
        economic_meta: EconomicMeta {
            capital_source: CapitalSourceKind::Own,
            debt_lifecycle: DebtLifecycle::None,
            market_interaction: MarketInteraction::None,
            liquidity_interaction: LiquidityInteraction::None,
        },
        counterparty_addresses: vec![Address::from([0x22; 20])],
        economic_summary: EconomicSummary::default(),
        economic_narrative: EconomicNarrative {
            strategy: StrategyDimensions {
                funding_strategy: FundingStrategy::None,
                capital_model: CapitalModel {
                    borrowed_capital: false,
                    external_capital_required: false,
                    atomic_closure: false,
                },
                supply_effect: NarrativeSupplyEffect::None,
            },
            route: vec![],
            profit: vec![],
            liquidation_shaped: false,
        },
        block_miner: None,
        intent,
        intent_confidence,
        label_source: paralens::LabelSource::Scorer,
        state_score_agreement: paralens::LabelAgreement::Neither,
        economic_state_strategy: None,
        scorer_strategy: strategy,
        economic_state_confidence: 0.0,
        arbitration_reason_codes: vec![],
        tx_roles: paralens::TransactionRoles::fallback(Address::from([0x11; 20])),
    }
}

fn dummy_pnl(strategy_net: f64, capital_usd: f64) -> TransactionPnL {
    TransactionPnL {
        block_number: 0,
        block_timestamp: 0,
        net_balance_change_usd: strategy_net,
        strategy_net_after_costs_usd: strategy_net,
        atomic_profit_usd: None,
        execution_pnl_usd: strategy_net,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: capital_usd,
        is_closed_cycle: true,
        gas_cost_usd: 0.5,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        per_asset_net: vec![AssetPnL {
            asset: AssetId::NativeEth,
            net_amount: I256::ZERO,
            decimals: 18,
            price_used: 2000.0,
            usd_value: strategy_net,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 0.95,
        }],
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence::from_score(0.95),
        valuation_warnings: vec![],
        net_flow_usd: strategy_net,
        trusted_flow_usd: strategy_net,
        untrusted_flow_usd: 0.0,
    }
}

fn zero_gas() -> GasAccounting {
    GasAccounting {
        gas_used: U256::ZERO,
        base_fee: None,
        priority_fee_per_gas: U256::ZERO,
        proposer_reward: U256::ZERO,
        burned_base_fee: U256::ZERO,
    }
}

#[test]
fn decision_snapshot_matrix_is_stable() {
    let dex = Address::from([0x22; 20]);
    let registry = FixtureRegistry::new(vec![(dex, ProtocolCategory::DexRouter, "Uniswap")]);
    let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::SpotTrade));
    semantic.structural_profile.topology = TopologyKind::SingleExchange;

    let pnl = dummy_pnl(120.0, 20_000.0);
    let derived = compute_derived(
        &pnl,
        &semantic,
        &zero_gas(),
        &ExecutionOutcome::Success {
            gas_used: U256::ZERO,
        },
    );
    let response = build_decision_view(
        &tx_class_economic(&semantic),
        &semantic,
        Some(&derived),
        Some(&pnl),
        &ProtocolIntelligence::default(),
        &registry,
        &DecisionCalibrationConfig::default(),
    );
    let snapshot = serde_json::json!({
        "action": response.final_decision.action,
        "mode": response.observability.mode,
        "edge_class": response.economic_verdict.edge_class,
        "has_edge": response.economic_verdict.has_edge,
        "identity": response.protocol_roles[0].identity,
    });
    let expected = serde_json::json!({
        "action": "ignore",
        "mode": "full_context",
        "edge_class": "none",
        "has_edge": false,
        "identity": "known",
    });
    assert_eq!(snapshot, expected);
}
