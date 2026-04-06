use ahash::AHashMap;
use alloy_primitives::{Address, I256, U256};
use paralens::decision::types::{ActionType, DecisionMode, EdgeClass, FailureMode, ProtocolIdentity};
use paralens::engine::{AssetId, ExecutionOutcome, FlowState, Primitive, Transfer};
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
            (paralens::Intent::PositionManage, 0.95)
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
    }
}

fn dummy_transfer(from: Address, to: Address, usd_amount: u64) -> Transfer {
    Transfer {
        transfer_id: 1,
        from,
        to,
        asset: AssetId::NativeEth,
        amount: U256::from(usd_amount) * U256::from(10u64).pow(U256::from(18u64)),
        execution_index: 0,
        call_depth: 0,
    }
}

fn dummy_pnl(realized_pnl_usd: f64, capital_usd: f64) -> TransactionPnL {
    TransactionPnL {
        block_number: 0,
        block_timestamp: 0,
        net_balance_change_usd: realized_pnl_usd,
        net_flow_usd: realized_pnl_usd,
        realized_pnl_usd,
        execution_pnl_usd: realized_pnl_usd,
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
            usd_value: realized_pnl_usd,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 0.95,
        }],
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence::from_score(0.95),
        valuation_warnings: vec![],
        trusted_flow_usd: realized_pnl_usd,
        untrusted_flow_usd: 0.0,
    }
}

fn empty_flow() -> FlowState {
    FlowState {
        per_address_asset: AHashMap::new(),
        flow_hash: [0u8; 32],
        conservation_warnings: vec![],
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
fn fixture_semantic_only_transfer_is_stable() {
    let registry = FixtureRegistry::new(vec![]);
    let semantic = dummy_semantic(Some(paralens::SemanticStrategy::OneSidedOutflow));
    let flow = empty_flow();
    let transfers = vec![dummy_transfer(semantic.initiator, Address::from([0x22; 20]), 1)];
    let response = build_decision_view(
        &tx_class_economic(&semantic),
        &semantic,
        None,
        None,
        &flow,
        &transfers,
        &Vec::<Primitive>::new(),
        &ProtocolIntelligence::default(),
        &registry,
        &DecisionCalibrationConfig::default(),
    );

    assert_eq!(response.observability.mode, DecisionMode::SemanticOnly);
    assert_eq!(response.final_decision.action, ActionType::Ignore);
    assert_eq!(response.economic_verdict.edge_class, EdgeClass::None);
}

#[test]
fn fixture_swap_with_context_monitors() {
    let dex = Address::from([0x22; 20]);
    let registry = FixtureRegistry::new(vec![(dex, ProtocolCategory::DexRouter, "Uniswap")]);
    let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::SpotTrade));
    semantic.structural_profile.topology = TopologyKind::SingleExchange;

    let flow = empty_flow();
    let transfers = vec![dummy_transfer(semantic.initiator, dex, 20_000)];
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
        &flow,
        &transfers,
        &Vec::<Primitive>::new(),
        &ProtocolIntelligence::default(),
        &registry,
        &DecisionCalibrationConfig::default(),
    );

    assert_eq!(response.observability.mode, DecisionMode::FullContext);
    assert_eq!(response.final_decision.action, ActionType::Monitor);
    assert!(response
        .protocol_roles
        .iter()
        .all(|entry| entry.identity == ProtocolIdentity::Known));
}

#[test]
fn fixture_borrow_risk_alert() {
    let lending = Address::from([0x22; 20]);
    let registry = FixtureRegistry::new(vec![(lending, ProtocolCategory::Lending, "Aave")]);
    let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::Borrow));
    semantic.strategy_result.ambiguous = true;
    semantic.decision_ambiguous = true;
    semantic.structural_profile.topology = TopologyKind::Complex;

    let flow = empty_flow();
    let transfers = vec![dummy_transfer(semantic.initiator, lending, 150_000)];
    let pnl = dummy_pnl(-2000.0, 150_000.0);
    let mut calibration = DecisionCalibrationConfig::default();
    calibration.risk_alert_threshold = 0.60;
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
        &flow,
        &transfers,
        &Vec::<Primitive>::new(),
        &ProtocolIntelligence::default(),
        &registry,
        &calibration,
    );

    assert_eq!(response.final_decision.action, ActionType::RiskAlert);
    assert!(response.scores.risk >= 0.60);
}

#[test]
fn fixture_roundtrip_gas_loss_reports_no_edge() {
    let dex = Address::from([0x22; 20]);
    let registry = FixtureRegistry::new(vec![(dex, ProtocolCategory::DexRouter, "Uniswap")]);
    let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::SpotTrade));
    semantic.structural_profile.topology = TopologyKind::RoundTrip;
    semantic.economic_summary.capital_cycle = true;
    semantic.execution_graph.has_cycle = true;
    semantic.economic_narrative.route = vec![];

    let flow = empty_flow();
    let transfers = vec![dummy_transfer(semantic.initiator, dex, 5_000)];
    let pnl = dummy_pnl(-5.0, 5_000.0);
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
        &flow,
        &transfers,
        &Vec::<Primitive>::new(),
        &ProtocolIntelligence::default(),
        &registry,
        &DecisionCalibrationConfig::default(),
    );

    assert!(!response.economic_verdict.has_edge);
    assert_eq!(response.economic_verdict.failure_mode, FailureMode::NoAlpha);
    assert!(response
        .final_decision
        .reasoning
        .contains("No economic edge detected"));
}

#[test]
fn fixture_unknown_identity_forces_partial_context() {
    let registry = FixtureRegistry::new(vec![]);
    let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::SpotTrade));
    semantic.structural_profile.topology = TopologyKind::SingleExchange;
    semantic.economic_narrative.route = vec![];
    semantic.economic_summary.counterparty_roles.clear();

    let flow = empty_flow();
    let transfers = vec![dummy_transfer(semantic.initiator, Address::from([0x22; 20]), 12_000)];
    let pnl = dummy_pnl(50.0, 12_000.0);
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
        &flow,
        &transfers,
        &Vec::<Primitive>::new(),
        &ProtocolIntelligence::default(),
        &registry,
        &DecisionCalibrationConfig::default(),
    );

    assert_eq!(response.observability.mode, DecisionMode::PartialContext);
    assert!(response
        .observability
        .missing_inputs
        .iter()
        .any(|missing| missing == "protocol_identity_unresolved"));
}

#[test]
fn fixture_regression_matrix_basic_archetypes() {
    let registry = FixtureRegistry::new(vec![(Address::from([0x22; 20]), ProtocolCategory::DexRouter, "Uni")]);
    let mut calibration = DecisionCalibrationConfig::default();
    calibration.risk_alert_threshold = 0.60;

    let scenarios = vec![
        (
            "semantic_only_transfer",
            dummy_semantic(Some(paralens::SemanticStrategy::OneSidedOutflow)),
            None,
            None,
            ActionType::Ignore,
            DecisionMode::SemanticOnly,
            EdgeClass::None,
        ),
        (
            "profitable_swap",
            {
                let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::SpotTrade));
                semantic.structural_profile.topology = TopologyKind::SingleExchange;
                semantic
            },
            Some(dummy_pnl(120.0, 20_000.0)),
            Some(20_000_u64),
            ActionType::Monitor,
            DecisionMode::FullContext,
            EdgeClass::Weak,
        ),
        (
            "ambiguous_borrow",
            {
                let mut semantic = dummy_semantic(Some(paralens::SemanticStrategy::Borrow));
                semantic.strategy_result.ambiguous = true;
                semantic.decision_ambiguous = true;
                semantic.structural_profile.topology = TopologyKind::Complex;
                semantic
            },
            Some(dummy_pnl(-2000.0, 150_000.0)),
            Some(150_000_u64),
            ActionType::RiskAlert,
            DecisionMode::FullContext,
            // No persona-driven followability boost: negative net + opportunity below edge min ⇒ no priced edge, but risk still alerts.
            EdgeClass::None,
        ),
    ];

    for (name, semantic, pnl_opt, capital_opt, expected_action, expected_mode, expected_edge) in scenarios {
        let flow = empty_flow();
        let transfers = vec![dummy_transfer(
            semantic.initiator,
            Address::from([0x22; 20]),
            capital_opt.unwrap_or(1),
        )];
        let derived = pnl_opt.as_ref().map(|pnl| {
            compute_derived(
                pnl,
                &semantic,
                &zero_gas(),
                &ExecutionOutcome::Success {
                    gas_used: U256::ZERO,
                },
            )
        });
        let response = build_decision_view(
            &tx_class_economic(&semantic),
            &semantic,
            derived.as_ref(),
            pnl_opt.as_ref(),
            &flow,
            &transfers,
            &Vec::<Primitive>::new(),
            &ProtocolIntelligence::default(),
            &registry,
            &calibration,
        );

        assert_eq!(response.final_decision.action, expected_action, "{name}");
        assert_eq!(response.observability.mode, expected_mode, "{name}");
        assert_eq!(response.economic_verdict.edge_class, expected_edge, "{name}");
    }
}
