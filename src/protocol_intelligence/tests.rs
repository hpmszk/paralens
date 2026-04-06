//! Tests for Protocol Intelligence Layer — validates all fixed failure modes.

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};
    use crate::protocol_intelligence::{
        AddressRole, ProtocolAction, ProtocolIntelligence,
        apply_overrides, classify_address, is_receipt_token,
    };
    use crate::semantic::scorer::{score_all, ClassificationConfidence, GateDecision};
    use crate::semantic::scorers::{ArbitrageScorer, BorrowScorer};
    use crate::semantic::scorer::StrategyScorer;
    use crate::semantic::signals::ScoringContext;
    use crate::SemanticStrategy;
    use crate::stratergy_topology::StructuralRegime;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    fn make_flow(entries: Vec<((Address, AssetId), FlowEntry)>) -> FlowState {
        FlowState {
            per_address_asset: entries.into_iter().collect(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        }
    }

    // -----------------------------------------------------------------------
    // F2: Aggregator multi-hop swap → MUST NOT be Arbitrage
    // -----------------------------------------------------------------------

    #[test]
    fn aggregator_multi_hop_swap_not_arbitrage() {
        // A→B→C linear multi-hop through aggregator. No cycle.
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let c = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, a), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(100u64), net: -I256::from_raw(U256::from(100u64)) }),
            ((user, c), FlowEntry { gross_in: U256::from(300u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(300u64)) }),
            ((pool1, a), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, b), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, b), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, c), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(300u64), net: -I256::from_raw(U256::from(300u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![a, b], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![b, c], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);

        // ArbitrageScorer should be BLOCKED — no cycle
        let gate = ArbitrageScorer.semantic_gate(&ctx);
        assert_eq!(gate, GateDecision::Blocked("no_arbitrage_cycle_detected"));

        // Full scoring should classify as SpotTrade
        let result = score_all(&ctx);
        assert_ne!(result.label, Some(SemanticStrategy::Arbitrage),
            "aggregator multi-hop should NOT be classified as Arbitrage");
        // SpotTrade is the most likely winner
        if let Some(label) = result.label {
            assert_eq!(label, SemanticStrategy::SpotTrade,
                "aggregator multi-hop should be SpotTrade, got {:?}", label);
        }
    }

    // -----------------------------------------------------------------------
    // F1: Yield farming (deposit + reward swap) → NOT FlashLoanArbitrage
    // -----------------------------------------------------------------------

    #[test]
    fn yield_farming_not_flash_loan_arbitrage() {
        // Yield farming: mint (deposit receipt) + exchange (swap reward).
        // No round-trip / flash loan.
        let user = addr(1);
        let pool = addr(2);
        let deposit_token = AssetId::Erc20(addr(0xaa));
        let reward_token = AssetId::Erc20(addr(0xbb));
        let receipt = AssetId::Erc20(addr(0xcc));
        let flow = make_flow(vec![
            ((user, deposit_token), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(1000u64), net: -I256::from_raw(U256::from(1000u64)) }),
            ((user, receipt), FlowEntry { gross_in: U256::from(1000u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(1000u64)) }),
            ((user, reward_token), FlowEntry { gross_in: U256::from(50u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(50u64)) }),
            ((pool, deposit_token), FlowEntry { gross_in: U256::from(1000u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(1000u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Mint, vec![Address::ZERO, user], vec![receipt], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool], vec![deposit_token, reward_token], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::General);
        let result = score_all(&ctx);

        assert_ne!(result.label, Some(SemanticStrategy::FlashLoanArbitrage),
            "yield farming should NOT be FlashLoanArbitrage");
        assert_ne!(result.label, Some(SemanticStrategy::FlashLoanLiquidation),
            "yield farming should NOT be FlashLoanLiquidation");
    }

    // -----------------------------------------------------------------------
    // F5: LP removal + swap → NOT Liquidation
    // -----------------------------------------------------------------------

    #[test]
    fn lp_removal_plus_swap_not_liquidation() {
        // LP removal: burn LP token + exchange one received asset for another.
        // The burn asset IS used in the exchange — this is LP removal, not liquidation.
        let user = addr(1);
        let lp_pool = addr(2);
        let swap_pool = addr(3);
        let lp_token = AssetId::Erc20(addr(0xaa));
        let token_a = AssetId::Erc20(addr(0xbb));
        let token_b = AssetId::Erc20(addr(0xcc));
        let flow = make_flow(vec![
            ((user, lp_token), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(100u64), net: -I256::from_raw(U256::from(100u64)) }),
            ((user, token_a), FlowEntry { gross_in: U256::from(500u64), gross_out: U256::from(500u64), net: I256::ZERO }),
            ((user, token_b), FlowEntry { gross_in: U256::from(600u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(600u64)) }),
            ((lp_pool, lp_token), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((lp_pool, token_a), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(500u64), net: -I256::from_raw(U256::from(500u64)) }),
            ((swap_pool, token_a), FlowEntry { gross_in: U256::from(500u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(500u64)) }),
            ((swap_pool, token_b), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(600u64), net: -I256::from_raw(U256::from(600u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Burn, vec![user, Address::ZERO], vec![lp_token], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, swap_pool], vec![token_a, token_b], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::LiquidationLike);
        let result = score_all(&ctx);

        assert_ne!(result.label, Some(SemanticStrategy::Liquidation),
            "LP removal + swap should NOT be classified as Liquidation");
        assert_ne!(result.label, Some(SemanticStrategy::FlashLoanLiquidation),
            "LP removal + swap should NOT be classified as FlashLoanLiquidation");
    }

    // -----------------------------------------------------------------------
    // F6: Aave liquidation via protocol override → MUST be Liquidation
    // -----------------------------------------------------------------------

    #[test]
    fn protocol_override_forces_liquidation() {
        // Structural scoring might not confidently classify as liquidation,
        // but protocol action detection says it's a liquidation → override.
        let user = addr(1);
        let pool = addr(2);
        let a = AssetId::Erc20(addr(0xaa));
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, a), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(100u64), net: -I256::from_raw(U256::from(100u64)) }),
            ((user, b), FlowEntry { gross_in: U256::from(120u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(120u64)) }),
            ((pool, a), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool, b), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(120u64), net: -I256::from_raw(U256::from(120u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool], vec![a, b], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        let result = score_all(&ctx);

        // Protocol intelligence says this is a liquidation
        let intel = ProtocolIntelligence {
            action: Some(ProtocolAction::Liquidation),
            address_roles: vec![],
            has_receipt_tokens: false,
            receipt_token_addresses: vec![],
        };

        let overridden = apply_overrides(result, &intel, &ctx);
        assert_eq!(overridden.label, Some(SemanticStrategy::Liquidation),
            "protocol override should force Liquidation label");
        assert_eq!(overridden.confidence, ClassificationConfidence::High,
            "protocol-confirmed liquidation should have High confidence");
    }

    // -----------------------------------------------------------------------
    // Airdrop mint → NOT Borrow
    // -----------------------------------------------------------------------

    #[test]
    fn airdrop_mint_not_borrow() {
        // Airdrop: mint with zero outflow from initiator. Should NOT be Borrow.
        let user = addr(1);
        let minted_token = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((user, minted_token), FlowEntry {
                gross_in: U256::from(1000u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(1000u64)),
            }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Mint, vec![Address::ZERO, user], vec![minted_token], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::SupplyExpansion);

        // BorrowScorer's `single_outflow_asset` now requires exactly 1 outflow.
        // With zero outflows, this should not fire.
        let signals = BorrowScorer.evaluate(&ctx);
        let outflow_signal = signals.iter().find(|s| s.name == "single_outflow_asset");
        assert!(outflow_signal.is_some());
        assert!(!outflow_signal.unwrap().fired,
            "single_outflow_asset should NOT fire with zero outflows (airdrop)");
    }

    // -----------------------------------------------------------------------
    // Receipt token round-trip → NOT flash loan
    // -----------------------------------------------------------------------

    #[test]
    fn receipt_token_round_trip_not_flash_loan() {
        use crate::semantic::signals;

        // Vault deposit-withdraw cycle with receipt token.
        // Has RoundTripSameAsset + mint/burn of same asset → receipt pattern, not flash.
        let user = addr(1);
        let vault = addr(2);
        let underlying = AssetId::Erc20(addr(0xaa));
        let receipt = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, underlying), FlowEntry {
                gross_in: U256::from(100u64),
                gross_out: U256::from(100u64),
                net: I256::ZERO,
            }),
            ((user, receipt), FlowEntry {
                gross_in: U256::from(100u64),
                gross_out: U256::from(100u64),
                net: I256::ZERO,
            }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::RoundTripSameAsset, vec![user, vault], vec![underlying], vec![]),
            Primitive::new(PrimitiveKind::Mint, vec![Address::ZERO, user], vec![receipt], vec![]),
            Primitive::new(PrimitiveKind::Burn, vec![user, Address::ZERO], vec![receipt], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, vault], vec![underlying, receipt], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::FlashLike);

        // mint_burn_same_asset_initiator should suppress flash loan
        assert!(ctx.evidence.mint_burn_same_asset_initiator,
            "receipt token pattern should trigger mint_burn_same_asset_initiator");
        assert!(!signals::is_true_flash_loan(&ctx),
            "receipt token round-trip should NOT be classified as true flash loan");
        assert_eq!(signals::capital_source(&ctx), crate::CapitalSourceKind::Own,
            "receipt token pattern should classify as Own capital");
    }

    // -----------------------------------------------------------------------
    // Router involvement → downgrades arbitrage confidence
    // -----------------------------------------------------------------------

    #[test]
    fn router_downgrades_arbitrage_confidence() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        // Genuine cycle through pools
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::from(110u64), gross_out: U256::from(100u64), net: I256::from_raw(U256::from(10u64)) }),
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(110u64), net: -I256::from_raw(U256::from(110u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        let result = score_all(&ctx);

        // Simulate a router being present
        let intel = ProtocolIntelligence {
            action: None,
            address_roles: vec![(addr(10), AddressRole::Router)],
            has_receipt_tokens: false,
            receipt_token_addresses: vec![],
        };

        let overridden = apply_overrides(result, &intel, &ctx);
        if overridden.label == Some(SemanticStrategy::Arbitrage) {
            assert_ne!(overridden.confidence, ClassificationConfidence::High,
                "router involvement should downgrade arbitrage confidence");
            assert!(overridden.ambiguity_reasons.contains(&"router_involvement_detected"));
        }
    }

    #[test]
    fn router_with_non_router_role_does_not_downgrade_arbitrage() {
        use crate::semantic::scorer::ClassificationConfidence;

        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::from(110u64), gross_out: U256::from(100u64), net: I256::from_raw(U256::from(10u64)) }),
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(110u64), net: -I256::from_raw(U256::from(110u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        let result = score_all(&ctx);

        // Include a router plus a lending pool role; this must NOT trigger router-only normalization.
        let intel = ProtocolIntelligence {
            action: None,
            address_roles: vec![
                (addr(10), AddressRole::Router),
                (addr(11), AddressRole::LendingPool),
            ],
            has_receipt_tokens: false,
            receipt_token_addresses: vec![],
        };

        let overridden = apply_overrides(result.clone(), &intel, &ctx);
        assert_eq!(
            overridden.confidence, result.confidence,
            "mixed router + non-router roles should not trigger router-only normalization"
        );
        assert!(
            !overridden.ambiguity_reasons.contains(&"router_involvement_detected"),
            "mixed roles should not add router_involvement_detected reason"
        );

        // If this happened to be Arbitrage with High confidence, it must remain unchanged.
        if result.label == Some(SemanticStrategy::Arbitrage)
            && result.confidence == ClassificationConfidence::High
        {
            assert_eq!(overridden.confidence, ClassificationConfidence::High);
        }
    }

    // -----------------------------------------------------------------------
    // strongly_not_equal with single-sided deltas → false (not true)
    // -----------------------------------------------------------------------

    #[test]
    fn strongly_not_equal_single_sided_returns_false() {
        use crate::semantic::signals;

        // Only positive delta, no negative — should return false, not true.
        let user = addr(1);
        let a = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((user, a), FlowEntry {
                gross_in: U256::from(1000u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(1000u64)),
            }),
        ]);
        let ctx = ScoringContext::new(&flow, &[], &[], user, user, StructuralRegime::General);
        assert!(!signals::strongly_not_equal_raw_amounts(&ctx, 100),
            "single-sided delta should return false (fixed from true)");
    }

    // -----------------------------------------------------------------------
    // Address role classification
    // -----------------------------------------------------------------------

    #[test]
    fn known_addresses_classified_correctly() {
        // 1inch v5 Router
        let oneinch: Address = "0x1111111254EEB25477B68fb85Ed929f73A960582".parse().unwrap();
        assert_eq!(classify_address(&oneinch), AddressRole::Router);

        // Aave V3 Pool
        let aave_v3: Address = "0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2".parse().unwrap();
        assert_eq!(classify_address(&aave_v3), AddressRole::LendingPool);

        // Lido stETH
        let steth: Address = "0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84".parse().unwrap();
        assert_eq!(classify_address(&steth), AddressRole::Staking);

        // Unknown address
        assert_eq!(classify_address(&addr(42)), AddressRole::Unknown);
    }

    // -----------------------------------------------------------------------
    // Receipt token detection
    // -----------------------------------------------------------------------

    #[test]
    fn known_receipt_tokens_detected() {
        // stETH is a receipt token
        let steth: Address = "0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84".parse().unwrap();
        assert!(is_receipt_token(&steth));

        // cDAI
        let cdai: Address = "0x5d3a536E4D6DbD6114cc1Ead35777bAB948E3643".parse().unwrap();
        assert!(is_receipt_token(&cdai));

        // Random address is not a receipt token
        assert!(!is_receipt_token(&addr(42)));
    }

    // -----------------------------------------------------------------------
    // Fee-on-transfer token swap → still classified correctly
    // -----------------------------------------------------------------------

    #[test]
    fn fee_on_transfer_swap_still_classified() {
        // Fee-on-transfer: initiator sends 100 but receiver gets 97 (3% fee burned).
        // Should still classify as SpotTrade.
        let user = addr(1);
        let pool = addr(2);
        let fee_token = AssetId::Erc20(addr(0xaa));
        let other = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, fee_token), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(100u64), net: -I256::from_raw(U256::from(100u64)) }),
            ((user, other), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool, fee_token), FlowEntry { gross_in: U256::from(97u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(97u64)) }),
            ((pool, other), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool], vec![fee_token, other], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        let result = score_all(&ctx);

        // Should still activate — the initiator has clear 1-in/1-out exchange pattern
        assert!(result.label.is_some(), "fee-on-transfer swap should still be classified");
        assert_eq!(result.label, Some(SemanticStrategy::SpotTrade),
            "fee-on-transfer swap should be SpotTrade");
    }
}
