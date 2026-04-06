//! Unit tests for product API: tier selection, summary, value invariant, ROI suppression, validation.

use alloy_primitives::{Address, I256, U256};
use paralens::product_api::{
    build_product_response, validate_product_response, AssetRef, ProductTxResponse, Tier1Details,
    Tier1NetEffect, Tier1Transfer, TierDetails, TxMeta, ValidationError, ValueBreakdown,
    ValueComponents,
};
use paralens::{
    engine::{AssetId, ExecutionOutcome, FlowState, GasAccounting, Transfer},
    pnl::types::{AssetPnL, TransactionPnL, ValuationConfidence},
    semantic::{
        EconomicMeta, EconomicNarrative, EconomicSummary, SemanticClassification,
        StrategyDimensions,
    },
};
use paralens::{
    CapitalModel, ClassificationConfidence, CompositeComplexity, ExecutionGraphMetadata,
    FundingStrategy, Intent, NarrativeSupplyEffect, OutcomeKind,
    PrimitiveKind, StrategyClassification, StrategyResult, StructuralRegime, SupplyEffect,
    TopologyKind, TransactionClass,
};

fn dummy_semantic_simple() -> SemanticClassification {
    let initiator = Address::ZERO;
    SemanticClassification {
        primitive: PrimitiveKind::SingleAssetOutflow,
        initiator,
        semantic_strategy: Some(paralens::SemanticStrategy::OneSidedOutflow),
        structural_profile: StrategyClassification {
            topology: TopologyKind::PureTransfer,
            outcome: OutcomeKind::Neutral,
            supply: SupplyEffect::None,
            regime: StructuralRegime::TransferOnly,
        },
        execution_graph: ExecutionGraphMetadata {
            component_count: 1,
            largest_component_size: 1,
            has_cycle: false,
            relay_like_addresses: Vec::new(),
        },
        strategy_result: StrategyResult {
            label: Some(paralens::SemanticStrategy::OneSidedOutflow),
            primary: None,
            activated: Vec::new(),
            all_scores: Vec::new(),
            evidence_breakdown: Vec::new(),
            composite: false,
            composite_complexity: CompositeComplexity::None,
            hybrid: false,
            ambiguous: false,
            confidence: ClassificationConfidence::High,
            ambiguity_reasons: Vec::new(),
        },
        decision_confidence: ClassificationConfidence::High,
        decision_ambiguous: false,
        decision_ambiguity_reasons: Vec::new(),
        economic_meta: EconomicMeta {
            capital_source: paralens::CapitalSourceKind::Own,
            debt_lifecycle: paralens::DebtLifecycle::None,
            market_interaction: paralens::MarketInteraction::None,
            liquidity_interaction: paralens::LiquidityInteraction::None,
        },
        counterparty_addresses: vec![Address::from([1u8; 20])],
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
        intent: Intent::Transfer,
        intent_confidence: 0.95,
    }
}

fn dummy_pnl(realized: f64, gas: f64) -> TransactionPnL {
    TransactionPnL {
        block_number: 0,
        block_timestamp: 0,
        net_balance_change_usd: realized,
        net_flow_usd: realized,
        realized_pnl_usd: realized,
        execution_pnl_usd: realized,
        unrealized_pnl_usd: 0.0,
        execution_capital_deployed_usd: 0.0,
        is_closed_cycle: false,
        gas_cost_usd: gas,
        flash_loan_fees_usd: 0.0,
        proposer_payment_usd: 0.0,
        contains_open_exposure: false,
        contains_new_debt: false,
        valuation_confidence: ValuationConfidence {
            score: 0.95,
            tier: paralens::pnl::types::ConfidenceTier::High,
        },
        per_asset_net: vec![AssetPnL {
            asset: AssetId::NativeEth,
            net_amount: I256::ZERO,
            decimals: 18,
            price_used: 2000.0,
            usd_value: realized,
            valuation_method: paralens::pnl::types::ValuationMethod::DirectOracle,
            price_source: paralens::pnl::types::PriceSource::ChainlinkFeed,
            confidence: 0.95,
        }],
        valuation_warnings: vec![],
        trusted_flow_usd: realized,
        untrusted_flow_usd: 0.0,
    }
}

fn dummy_transfer() -> Transfer {
    Transfer {
        transfer_id: 0,
        from: Address::ZERO,
        to: Address::from([1u8; 20]),
        asset: AssetId::NativeEth,
        amount: U256::from(1u64) * U256::from(10u64).pow(U256::from(18u64)),
        execution_index: 0,
        call_depth: 0,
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

fn empty_flow() -> FlowState {
    FlowState {
        per_address_asset: Default::default(),
        flow_hash: [0u8; 32],
        conservation_warnings: Vec::new(),
    }
}

#[test]
fn test_validate_value_invariant() {
    let mut response = ProductTxResponse {
        version: "2026-03-18".to_string(),
        tx: TxMeta {
            chain: "ethereum".to_string(),
            hash: "0x0".to_string(),
            status: "success".to_string(),
            block_number: 0,
            timestamp: 0,
            timestamp_iso: "".to_string(),
            initiator: "0x0".to_string(),
        },
        complexity_tier: 1,
        tx_type: paralens::product_api::TxType::Transfer,
        intent: paralens::product_api::Intent::Send,
        intent_confidence: paralens::product_api::ConfidenceTier::High,
        intent_source: None,
        summary: "Short.".to_string(),
        value: ValueBreakdown {
            net_usd: -10.0,
            components: ValueComponents {
                asset_flow_usd: -9.0,
                gas_usd: -1.0,
                protocol_fees_usd: 0.0,
                other_fees_usd: 0.0,
            },
            valuation_confidence: paralens::product_api::ValuationConfidence::High,
        },
        warnings: Vec::new(),
        entities: Vec::new(),
        failure: None,
        details: TierDetails::Tier1(Tier1Details {
            transfer: Tier1Transfer {
                from: "0x0".to_string(),
                to: "0x1".to_string(),
                asset: AssetRef {
                    symbol: "ETH".to_string(),
                    address: None,
                    decimals: 18,
                },
                amount: "0".to_string(),
                usd_value: 0.0,
            },
            net_effect: Tier1NetEffect {
                direction: "outflow".to_string(),
                net_usd: -10.0,
            },
            counterparty: None,
        }),
    };
    assert!(validate_product_response(&response).is_ok());

    response.value.net_usd = -99.0;
    let err = validate_product_response(&response).unwrap_err();
    assert!(matches!(
        err,
        ValidationError::ValueInvariantViolation { .. }
    ));
}

#[test]
fn test_validate_summary_length() {
    let response = ProductTxResponse {
        version: "2026-03-18".to_string(),
        tx: TxMeta {
            chain: "ethereum".to_string(),
            hash: "0x0".to_string(),
            status: "success".to_string(),
            block_number: 0,
            timestamp: 0,
            timestamp_iso: "".to_string(),
            initiator: "0x0".to_string(),
        },
        complexity_tier: 1,
        tx_type: paralens::product_api::TxType::Transfer,
        intent: paralens::product_api::Intent::Send,
        intent_confidence: paralens::product_api::ConfidenceTier::High,
        intent_source: None,
        summary: "x".repeat(150),
        value: ValueBreakdown {
            net_usd: -1.0,
            components: ValueComponents {
                asset_flow_usd: -1.0,
                gas_usd: 0.0,
                protocol_fees_usd: 0.0,
                other_fees_usd: 0.0,
            },
            valuation_confidence: paralens::product_api::ValuationConfidence::High,
        },
        warnings: Vec::new(),
        entities: Vec::new(),
        failure: None,
        details: TierDetails::Tier1(Tier1Details {
            transfer: Tier1Transfer {
                from: "0x0".to_string(),
                to: "0x1".to_string(),
                asset: AssetRef {
                    symbol: "ETH".to_string(),
                    address: None,
                    decimals: 18,
                },
                amount: "0".to_string(),
                usd_value: 0.0,
            },
            net_effect: Tier1NetEffect {
                direction: "outflow".to_string(),
                net_usd: -1.0,
            },
            counterparty: None,
        }),
    };
    let err = validate_product_response(&response).unwrap_err();
    assert!(matches!(err, ValidationError::SummaryTooLong(150)));
}

#[test]
fn test_build_product_response_tier1() {
    let semantic = dummy_semantic_simple();
    let transfer = dummy_transfer();
    let pnl = dummy_pnl(-100.0, 1.0);
    let outcome = ExecutionOutcome::Success {
        gas_used: U256::ZERO,
    };
    let class = TransactionClass::EconomicStrategy(StrategyClassification {
        topology: TopologyKind::PureTransfer,
        outcome: OutcomeKind::Neutral,
        supply: SupplyEffect::None,
        regime: StructuralRegime::TransferOnly,
    });

    let result = build_product_response(
        "0xabc",
        &outcome,
        &zero_gas(),
        &[transfer],
        &empty_flow(),
        &[],
        &semantic,
        Some(&pnl),
        &class,
        0,
        Some(1000),
        "ethereum",
        None,
    )
    .unwrap();

    assert_eq!(result.complexity_tier, 1);
    assert_eq!(result.tx_type, paralens::product_api::TxType::Transfer);
    assert_eq!(result.intent, paralens::product_api::Intent::Send);
    assert!(result.summary.len() <= 120);
}
