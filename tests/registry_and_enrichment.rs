//! Integration tests for protocol registry, stablecoin registry, balance
//! simulation, and execution quality computation.

use std::collections::HashMap;

use ahash::AHashMap;

use alloy_primitives::{Address, I256, U256};
use paralens::engine::{
    movement_id_synthetic, AssetId, ExecutionGraphMetadata, FlowState, GasAccounting, MovementSource,
    PrimitiveKind,
};
use paralens::pnl::balance_simulation::simulate_peak_capital_at_risk;
use paralens::pnl::execution_quality::compute_execution_quality;
use paralens::pnl::types::{
    AssetPnL, ConfidenceTier, PriceSource, TransactionPnL, ValuationConfidence, ValuationMethod,
};
use paralens::registry::{JsonProtocolRegistry, ProtocolRegistry};
use paralens::{
    build_decision_view_from_analysis, compute_registry_intent,
    serialize_analytics, DecisionCalibrationConfig, Direction as RegistryDirection, EngineOutput,
    ExecutionOutcome, L7Hints, ProtocolIntelligence, RawTransaction, RegistryIntent, Transfer,
    TxAnalysis,
};

fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

// ---------------------------------------------------------------------------
// Protocol registry tests
// ---------------------------------------------------------------------------

#[test]
fn protocol_registry_loads_from_json() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json");
    assert!(
        reg.is_ok(),
        "Failed to load protocol_registry.json: {:?}",
        reg.err()
    );
    let reg = reg.unwrap();
    let stats = reg.stats();
    assert!(
        stats.protocol_count > 50,
        "Expected >50 protocols, got {}",
        stats.protocol_count
    );
    assert!(
        stats.address_count > 200,
        "Expected >200 addresses, got {}",
        stats.address_count
    );
}

#[test]
fn protocol_registry_lookup_known_address() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json").unwrap();
    // Uniswap V3 SwapRouter02: 0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45
    let uniswap_router: Address = "0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45"
        .parse()
        .unwrap();
    let info = reg.lookup_protocol(&uniswap_router);
    assert!(info.is_some(), "Expected Uniswap router to be in registry");
    let info = info.unwrap();
    assert_eq!(info.id.0, "uniswap_v3");
    assert_eq!(info.category.as_str(), "DexRouter");
}

#[test]
fn protocol_registry_unknown_address_returns_none() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json").unwrap();
    let random: Address = addr(0xFF);
    assert!(reg.lookup_protocol(&random).is_none());
}

#[test]
fn protocol_registry_labels_populated() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json").unwrap();
    // 1inch Aggregation Router V6
    let inch: Address = "0x111111125421ca6dc452d289314280a0f8842a65"
        .parse()
        .unwrap();
    let info = reg.lookup_protocol(&inch);
    assert!(info.is_some());
    let info = info.unwrap();
    assert!(
        info.contract_label.is_some(),
        "Expected contract label from labels map"
    );
}

// ---------------------------------------------------------------------------
// Stablecoin loading tests
// ---------------------------------------------------------------------------

#[test]
fn stablecoins_loaded_from_json() {
    use paralens::pnl::price::constants::{KNOWN_DECIMALS, STABLECOINS, STABLECOIN_CONFIDENCE};

    // USDC should be in the set.
    let usdc: Address = "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48"
        .parse()
        .unwrap();
    assert!(
        STABLECOINS.contains(&usdc),
        "USDC should be in stablecoins set"
    );

    // GHO is in the JSON but not in the old hardcoded set.
    let gho: Address = "0x40d16fc0246ad3160ccc09b8d0d3a2cd28ae6c2f"
        .parse()
        .unwrap();
    assert!(
        STABLECOINS.contains(&gho),
        "GHO should be in stablecoins set from JSON"
    );

    // Decimals from JSON should be merged into KNOWN_DECIMALS.
    assert_eq!(KNOWN_DECIMALS.get(&usdc), Some(&6));
    assert_eq!(KNOWN_DECIMALS.get(&gho), Some(&18));

    // Confidence should be < 1.0.
    assert!(
        STABLECOIN_CONFIDENCE < 1.0,
        "Stablecoin confidence should be < 1.0"
    );
    assert!(
        STABLECOIN_CONFIDENCE > 0.5,
        "Stablecoin confidence should be > 0.5"
    );
}

// ---------------------------------------------------------------------------
// Balance simulation tests
// ---------------------------------------------------------------------------

fn dummy_pnl_with_assets(assets: Vec<(AssetId, f64, u8)>) -> TransactionPnL {
    TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: 0.0,
        strategy_net_after_costs_usd: 0.0,
        atomic_profit_usd: None,
        execution_pnl_usd: 0.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 0.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 1.0,
            tier: ConfidenceTier::High,
        },
        per_asset_net: assets
            .into_iter()
            .map(|(asset, price, dec)| AssetPnL {
                asset,
                net_amount: I256::ZERO,
                decimals: dec,
                price_used: price,
                usd_value: 0.0,
                valuation_method: ValuationMethod::DirectOracle,
                price_source: PriceSource::ChainlinkFeed,
                confidence: 1.0,
            })
            .collect(),
        valuation_warnings: vec![],
        net_flow_usd: 0.0,
        trusted_flow_usd: 0.0,
        untrusted_flow_usd: 0.0,
    }
}

#[test]
fn balance_simulation_simple_outflow_then_inflow() {
    let initiator = addr(1);
    let pool = addr(10);
    let tx_hash = [0u8; 32];

    let transfers = vec![
        Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, 0),
            from: initiator,
            to: pool,
            asset: AssetId::NativeEth,
            amount: U256::from(1_000_000_000_000_000_000u128), // 1 ETH
            execution_index: 0,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        },
        Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, 1),
            from: pool,
            to: initiator,
            asset: AssetId::NativeEth,
            amount: U256::from(1_010_000_000_000_000_000u128), // 1.01 ETH
            execution_index: 1,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        },
    ];

    let pnl = dummy_pnl_with_assets(vec![(AssetId::NativeEth, 2000.0, 18)]);
    let car = simulate_peak_capital_at_risk(&pnl, &transfers, initiator);
    assert!(car.peak_capital_at_risk_usd.is_some());
    let peak = car.peak_capital_at_risk_usd.unwrap();
    assert!(
        peak > 1900.0 && peak < 2100.0,
        "Expected ~$2000, got {peak}"
    );
}

#[test]
fn balance_simulation_no_priced_assets() {
    let initiator = addr(1);
    let pnl = TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: 0.0,
        strategy_net_after_costs_usd: 0.0,
        atomic_profit_usd: None,
        execution_pnl_usd: 0.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 0.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 0.0,
            tier: ConfidenceTier::None,
        },
        per_asset_net: vec![],
        valuation_warnings: vec![],
        net_flow_usd: 0.0,
        trusted_flow_usd: 0.0,
        untrusted_flow_usd: 0.0,
    };
    let car = simulate_peak_capital_at_risk(&pnl, &[], initiator);
    assert!(car.peak_capital_at_risk_usd.is_none());
    assert_eq!(car.reason_code, Some("no_priced_assets".to_string()));
}

// ---------------------------------------------------------------------------
// Execution quality tests
// ---------------------------------------------------------------------------

#[test]
fn execution_quality_gas_alpha_ratio() {
    let initiator = addr(1);
    let pnl = TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: 100.0,
        strategy_net_after_costs_usd: 90.0,
        atomic_profit_usd: Some(100.0),
        execution_pnl_usd: 100.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 10.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 1.0,
            tier: ConfidenceTier::High,
        },
        per_asset_net: vec![AssetPnL {
            asset: AssetId::NativeEth,
            net_amount: I256::ZERO,
            decimals: 18,
            price_used: 2000.0,
            usd_value: 100.0,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 1.0,
        }],
        valuation_warnings: vec![],
        net_flow_usd: 100.0,
        trusted_flow_usd: 100.0,
        untrusted_flow_usd: 0.0,
    };

    let eq = compute_execution_quality(&pnl, &[], initiator, None);

    assert!(eq.gas_to_gross_alpha_ratio.is_some());
    let ratio = eq.gas_to_gross_alpha_ratio.unwrap();
    assert!(
        (ratio - 0.1).abs() < 1e-6,
        "Expected gas/alpha = 0.1, got {ratio}"
    );

    assert!(eq.net_alpha_retention_pct.is_some());
    let retention = eq.net_alpha_retention_pct.unwrap();
    assert!(
        (retention - 90.0).abs() < 1e-6,
        "Expected 90% retention, got {retention}"
    );

    assert!(
        !eq.reason_codes.is_empty(),
        "Should have reason codes for missing metrics"
    );
}

#[test]
fn execution_quality_no_alpha() {
    let initiator = addr(1);
    let pnl = TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: -5.0,
        strategy_net_after_costs_usd: -5.0,
        atomic_profit_usd: None,
        execution_pnl_usd: -5.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 5.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 1.0,
            tier: ConfidenceTier::High,
        },
        per_asset_net: vec![],
        valuation_warnings: vec![],
        net_flow_usd: -5.0,
        trusted_flow_usd: -5.0,
        untrusted_flow_usd: 0.0,
    };

    let eq = compute_execution_quality(&pnl, &[], initiator, None);
    assert!(eq.gas_to_gross_alpha_ratio.is_none());
    assert!(eq.net_alpha_retention_pct.is_none());
}

#[test]
fn execution_quality_reason_codes_present() {
    let initiator = addr(1);
    let pnl = TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: 100.0,
        strategy_net_after_costs_usd: 90.0,
        atomic_profit_usd: Some(100.0),
        execution_pnl_usd: 100.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 10.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 1.0,
            tier: ConfidenceTier::High,
        },
        per_asset_net: vec![AssetPnL {
            asset: AssetId::NativeEth,
            net_amount: I256::ZERO,
            decimals: 18,
            price_used: 2000.0,
            usd_value: 100.0,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 1.0,
        }],
        valuation_warnings: vec![],
        net_flow_usd: 100.0,
        trusted_flow_usd: 100.0,
        untrusted_flow_usd: 0.0,
    };

    let eq = compute_execution_quality(&pnl, &[], initiator, None);

    assert!(eq
        .reason_codes
        .iter()
        .any(|r| r.contains("price_improvement")));
    assert!(eq
        .reason_codes
        .iter()
        .any(|r| r.contains("realized_slippage")));
    assert!(eq
        .reason_codes
        .iter()
        .any(|r| r.contains("gas_competitiveness")));
}

#[test]
fn balance_simulation_no_initiator_flow() {
    let initiator = addr(1);
    let other = addr(2);
    let pnl = TransactionPnL {
        block_number: 1,
        block_timestamp: 1000,
        net_balance_change_usd: 0.0,
        strategy_net_after_costs_usd: 0.0,
        atomic_profit_usd: None,
        execution_pnl_usd: 0.0,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: 0.0,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 1.0,
            tier: ConfidenceTier::High,
        },
        per_asset_net: vec![AssetPnL {
            asset: AssetId::NativeEth,
            net_amount: I256::ZERO,
            decimals: 18,
            price_used: 2000.0,
            usd_value: 0.0,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 1.0,
        }],
        valuation_warnings: vec![],
        net_flow_usd: 0.0,
        trusted_flow_usd: 0.0,
        untrusted_flow_usd: 0.0,
    };

    let tx_hash = [0u8; 32];
    let transfers = vec![Transfer {
        transfer_id: movement_id_synthetic(&tx_hash, 0),
        from: other,
        to: addr(3),
        asset: AssetId::NativeEth,
        amount: U256::from(1_000_000_000_000_000_000u128),
        execution_index: 0,
        call_depth: 0,
        log_index: None,
        trace_raw_index: None,
        movement_source: MovementSource::Trace,
        host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
    }];

    let car = simulate_peak_capital_at_risk(&pnl, &transfers, initiator);
    assert!(car.peak_capital_at_risk_usd.is_none());
    assert_eq!(
        car.reason_code,
        Some("no_initiator_transfer_flow".to_string())
    );
}

// ---------------------------------------------------------------------------
// API response enrichment test
// ---------------------------------------------------------------------------

#[test]
fn analytics_response_includes_protocol_enrichment() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json").unwrap();
    let reg_ref: &dyn ProtocolRegistry = &reg;

    let gas = GasAccounting::default();
    let outcome = ExecutionOutcome::Success {
        gas_used: U256::ZERO,
    };
    let flow = FlowState {
        per_address_asset: AHashMap::new(),
        flow_hash: [0u8; 32],
        conservation_warnings: Vec::new(),
    };
    let class =
        paralens::TransactionClass::SystemOperation(paralens::SystemOperationKind::EmptyCall);

    let sem = paralens::SemanticClassification {
        primitive: PrimitiveKind::Unclassified,
        initiator: addr(1),
        effective_initiator: addr(1),
        user_boundary_address: addr(1),
        user_boundary_confidence: 1.0,
        user_boundary_derivation: paralens::UserBoundaryDerivationKind::SignerIsActor,
        semantic_strategy: None,
        structural_profile: paralens::StrategyClassification {
            topology: paralens::TopologyKind::PureTransfer,
            outcome: paralens::OutcomeKind::Neutral,
            supply: paralens::SupplyEffect::None,
            regime: paralens::StructuralRegime::General,
        },
        execution_graph: ExecutionGraphMetadata {
            component_count: 0,
            largest_component_size: 0,
            has_cycle: false,
            relay_like_addresses: Vec::new(),
        },
        strategy_result: paralens::StrategyResult {
            label: None,
            primary: None,
            activated: Vec::new(),
            all_scores: Vec::new(),
            evidence_breakdown: Vec::new(),
            composite: false,
            composite_complexity: paralens::CompositeComplexity::None,
            hybrid: false,
            ambiguous: false,
            confidence: paralens::ClassificationConfidence::High,
            ambiguity_reasons: Vec::new(),
        },
        decision_confidence: paralens::ClassificationConfidence::High,
        decision_ambiguous: false,
        decision_ambiguity_reasons: Vec::new(),
        economic_meta: paralens::EconomicMeta {
            capital_source: paralens::CapitalSourceKind::Own,
            debt_lifecycle: paralens::DebtLifecycle::None,
            market_interaction: paralens::MarketInteraction::None,
            liquidity_interaction: paralens::LiquidityInteraction::None,
        },
        counterparty_addresses: vec!["0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45"
            .parse()
            .unwrap()],
        economic_summary: paralens::EconomicSummary {
            capital_cycle: false,
            cycle_assets: Vec::new(),
            value_conserved: true,
            asset_conversion_paths: Vec::new(),
            asset_transformation: None,
            primary_recipient: None,
            counterparty_roles: Vec::new(),
            initiator_net_delta: HashMap::new(),
            supply_changes: HashMap::new(),
        },
        economic_narrative: paralens::EconomicNarrative {
            strategy: paralens::StrategyDimensions {
                funding_strategy: paralens::FundingStrategy::None,
                capital_model: paralens::CapitalModel {
                    borrowed_capital: false,
                    external_capital_required: false,
                    atomic_closure: false,
                },
                supply_effect: paralens::NarrativeSupplyEffect::None,
            },
            route: Vec::new(),
            profit: Vec::new(),
            liquidation_shaped: false,
        },
        block_miner: None,
        intent: paralens::Intent::Unknown,
        intent_confidence: 1.0,
        label_source: paralens::LabelSource::Scorer,
        state_score_agreement: paralens::LabelAgreement::Neither,
        economic_state_strategy: None,
        scorer_strategy: None,
        economic_state_confidence: 0.0,
        arbitration_reason_codes: vec![],
        tx_roles: paralens::TransactionRoles::fallback(addr(1)),
    };

    let raw = RawTransaction {
        hash: alloy_primitives::B256::ZERO,
        block_number: 0,
        tx_index: 0,
        from: Address::ZERO,
        to: None,
        value: alloy_primitives::U256::ZERO,
        gas_used: alloy_primitives::U256::ZERO,
        effective_gas_price: alloy_primitives::U256::ZERO,
        base_fee: None,
        miner: None,
        status: 1,
        logs: Vec::new(),
        traces: Vec::new(),
    };

    let analysis = TxAnalysis::assemble(
        &raw,
        &outcome,
        &gas,
        &class,
        &sem,
        None,
    );
    let engine = EngineOutput::new(flow, vec![], vec![]);
    let protocol_intel = ProtocolIntelligence::default();
    let decision_view = build_decision_view_from_analysis(
        &analysis,
        analysis.derived_metrics().as_ref(),
        &protocol_intel,
        reg_ref,
        &DecisionCalibrationConfig::default(),
    );
    let response = serialize_analytics(&analysis, &engine, &decision_view, reg_ref, None);

    assert!(!response.counterparties.is_empty());
    let cp = &response.counterparties[0];
    assert!(
        cp.protocol_name.is_some(),
        "Expected protocol name for Uniswap router"
    );
    assert_eq!(cp.protocol_name.as_deref(), Some("Uniswap V3"));
    assert_eq!(cp.protocol_category.as_deref(), Some("DexRouter"));
}

#[test]
fn registry_intent_detects_aggregator_routing_with_registry_meta() {
    let reg = JsonProtocolRegistry::load_from_path("config/protocol_registry.json").unwrap();
    let reg_ref: &dyn ProtocolRegistry = &reg;
    let initiator = addr(1);
    let aggregator: Address = "0x111111125421ca6dc452d289314280a0f8842a65"
        .parse()
        .unwrap();
    let usdc: Address = "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48"
        .parse()
        .unwrap();

    let tx_hash = [0u8; 32];
    let transfers = vec![
        Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, 0),
            from: initiator,
            to: aggregator,
            asset: AssetId::Erc20(usdc),
            amount: U256::from(200_000_000u64), // 200 USDC (6 decimals)
            execution_index: 0,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        },
        Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, 1),
            from: aggregator,
            to: initiator,
            asset: AssetId::NativeEth,
            amount: U256::from(100_000_000_000_000_000u128), // 0.1 ETH
            execution_index: 1,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        },
    ];

    let flow = FlowState {
        per_address_asset: AHashMap::new(),
        flow_hash: [0u8; 32],
        conservation_warnings: Vec::new(),
    };

    let primitives = vec![paralens::Primitive::new(
        PrimitiveKind::Exchange,
        vec![initiator, aggregator],
        vec![AssetId::Erc20(usdc), AssetId::NativeEth],
        vec![paralens::TransferRef(0), paralens::TransferRef(1)],
    )];

    let semantic = paralens::SemanticClassification {
        primitive: PrimitiveKind::Exchange,
        initiator,
        effective_initiator: initiator,
        user_boundary_address: initiator,
        user_boundary_confidence: 1.0,
        user_boundary_derivation: paralens::UserBoundaryDerivationKind::SignerIsActor,
        semantic_strategy: Some(paralens::SemanticStrategy::SpotTrade),
        structural_profile: paralens::StrategyClassification {
            topology: paralens::TopologyKind::PureTransfer,
            outcome: paralens::OutcomeKind::Neutral,
            supply: paralens::SupplyEffect::None,
            regime: paralens::StructuralRegime::General,
        },
        execution_graph: ExecutionGraphMetadata {
            component_count: 1,
            largest_component_size: 2,
            has_cycle: false,
            relay_like_addresses: vec![aggregator],
        },
        strategy_result: paralens::StrategyResult {
            label: Some(paralens::SemanticStrategy::SpotTrade),
            primary: None,
            activated: Vec::new(),
            all_scores: Vec::new(),
            evidence_breakdown: Vec::new(),
            composite: false,
            composite_complexity: paralens::CompositeComplexity::None,
            hybrid: false,
            ambiguous: false,
            confidence: paralens::ClassificationConfidence::High,
            ambiguity_reasons: Vec::new(),
        },
        decision_confidence: paralens::ClassificationConfidence::High,
        decision_ambiguous: false,
        decision_ambiguity_reasons: Vec::new(),
        economic_meta: paralens::EconomicMeta {
            capital_source: paralens::CapitalSourceKind::Own,
            debt_lifecycle: paralens::DebtLifecycle::None,
            market_interaction: paralens::MarketInteraction::SingleVenue,
            liquidity_interaction: paralens::LiquidityInteraction::None,
        },
        counterparty_addresses: vec![aggregator],
        economic_summary: paralens::EconomicSummary {
            capital_cycle: false,
            cycle_assets: Vec::new(),
            value_conserved: true,
            asset_conversion_paths: Vec::new(),
            asset_transformation: None,
            primary_recipient: Some(initiator),
            counterparty_roles: vec![(aggregator, paralens::CounterpartyRole::Relay)],
            initiator_net_delta: HashMap::new(),
            supply_changes: HashMap::new(),
        },
        economic_narrative: paralens::EconomicNarrative {
            strategy: paralens::StrategyDimensions {
                funding_strategy: paralens::FundingStrategy::PreFunded,
                capital_model: paralens::CapitalModel {
                    borrowed_capital: false,
                    external_capital_required: false,
                    atomic_closure: false,
                },
                supply_effect: paralens::NarrativeSupplyEffect::None,
            },
            route: Vec::new(),
            profit: Vec::new(),
            liquidation_shaped: false,
        },
        block_miner: None,
        intent: paralens::Intent::Swap,
        intent_confidence: 0.95,
        label_source: paralens::LabelSource::Scorer,
        state_score_agreement: paralens::LabelAgreement::Neither,
        economic_state_strategy: None,
        scorer_strategy: Some(paralens::SemanticStrategy::SpotTrade),
        economic_state_confidence: 0.0,
        arbitration_reason_codes: vec![],
        tx_roles: paralens::TransactionRoles::fallback(initiator),
    };

    let pnl = dummy_pnl_with_assets(vec![(AssetId::Erc20(usdc), 1.0, 6), (AssetId::NativeEth, 2000.0, 18)]);

    let l7 = L7Hints::from(&pnl);
    let out = compute_registry_intent(
        reg_ref,
        &transfers,
        &flow,
        initiator,
        &primitives,
        &semantic,
        Some(&l7),
    );

    assert!(out.registry_meta.address_count > 0);
    assert_ne!(out.registry_meta.hash, [0u8; 32]);
    assert!(out
        .signals
        .counterparties
        .iter()
        .any(|c| c.direction == RegistryDirection::Both));
    assert!(out
        .intents
        .iter()
        .any(|i| matches!(i.intent, RegistryIntent::AggregatorRouted)));
}
