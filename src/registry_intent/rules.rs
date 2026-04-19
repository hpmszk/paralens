use std::collections::HashMap;

use alloy_primitives::Address;

use crate::engine::{AssetId, Primitive, PrimitiveKind, Transfer};
use crate::registry::ProtocolCategory;

use super::{
    direction_from_flow, Direction, RegistryIntent, RegistryIntentScore, RegistrySignals,
    RoutingType, CONFIDENCE_HIGH, CONFIDENCE_LOW, CONFIDENCE_MEDIUM,
};

const NFT_FUNGIBLE_DUST_USD: f64 = 0.01;

fn has_exchange(primitives: &[Primitive]) -> bool {
    primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange)
}

fn has_mint_or_burn(primitives: &[Primitive]) -> bool {
    primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::Mint || p.kind == PrimitiveKind::Burn)
}

fn direction_for_category(signals: &RegistrySignals, category: ProtocolCategory) -> Direction {
    signals
        .category_flows
        .get(&category)
        .map(direction_from_flow)
        .unwrap_or(Direction::None)
}

fn has_nft_trade_pattern(
    transfers: &[Transfer],
    initiator: Address,
    price_map: &HashMap<AssetId, (f64, u8)>,
) -> bool {
    let mut has_nft = false;
    let mut fungible_in_usd = 0.0_f64;
    let mut fungible_out_usd = 0.0_f64;

    for t in transfers {
        match &t.asset {
            AssetId::Nft(_, _) | AssetId::Erc1155(_, _) => {
                has_nft = true;
            }
            AssetId::NativeEth | AssetId::Erc20(_) => {
                let value_usd = price_map
                    .get(&t.asset)
                    .map(|(price, decimals)| {
                        let amount = t.amount.to::<u128>() as f64 / 10_f64.powi(*decimals as i32);
                        amount * *price
                    })
                    .unwrap_or(0.0);
                if t.to == initiator {
                    fungible_in_usd += value_usd;
                } else if t.from == initiator {
                    fungible_out_usd += value_usd;
                }
            }
        }
    }

    let nft_to_user = transfers.iter().any(|t| {
        matches!(&t.asset, AssetId::Nft(_, _) | AssetId::Erc1155(_, _)) && t.to == initiator
    });
    let nft_from_user = transfers.iter().any(|t| {
        matches!(&t.asset, AssetId::Nft(_, _) | AssetId::Erc1155(_, _)) && t.from == initiator
    });

    has_nft
        && ((fungible_in_usd > NFT_FUNGIBLE_DUST_USD && fungible_out_usd > NFT_FUNGIBLE_DUST_USD)
            || (nft_to_user && fungible_out_usd > NFT_FUNGIBLE_DUST_USD)
            || (nft_from_user && fungible_in_usd > NFT_FUNGIBLE_DUST_USD))
}

#[allow(clippy::too_many_arguments)]
pub fn detect_registry_intents(
    signals: &RegistrySignals,
    transfers: &[Transfer],
    primitives: &[Primitive],
    initiator: Address,
    price_map: &HashMap<AssetId, (f64, u8)>,
) -> Vec<RegistryIntentScore> {
    let mut intents: Vec<RegistryIntentScore> = Vec::new();

    let push_directional = |intents: &mut Vec<RegistryIntentScore>,
                            intent_builder: fn(Direction) -> RegistryIntent,
                            direction: Direction,
                            confidence: f32| {
        if direction != Direction::None {
            intents.push(RegistryIntentScore {
                intent: intent_builder(direction),
                confidence,
            });
        }
    };

    // CEX
    if signals.categories_hit.contains(&ProtocolCategory::CexWallet) {
        let direction = direction_for_category(signals, ProtocolCategory::CexWallet);
        push_directional(
            &mut intents,
            RegistryIntent::CexInteraction,
            direction,
            CONFIDENCE_HIGH,
        );
    }

    // Bridge
    if signals.categories_hit.contains(&ProtocolCategory::Bridge) {
        let direction = direction_for_category(signals, ProtocolCategory::Bridge);
        push_directional(
            &mut intents,
            RegistryIntent::BridgeInteraction,
            direction,
            CONFIDENCE_HIGH,
        );
    }

    // NFT trade
    if signals
        .categories_hit
        .contains(&ProtocolCategory::NftMarketplace)
        && has_nft_trade_pattern(transfers, initiator, price_map)
    {
        intents.push(RegistryIntentScore {
            intent: RegistryIntent::NftTrade,
            confidence: CONFIDENCE_LOW,
        });
    }

    // Vault / LST / Lending / Perps
    if signals.categories_hit.contains(&ProtocolCategory::Vault) && has_mint_or_burn(primitives) {
        let direction = direction_for_category(signals, ProtocolCategory::Vault);
        push_directional(
            &mut intents,
            RegistryIntent::VaultInteraction,
            direction,
            CONFIDENCE_MEDIUM,
        );
    }
    if signals.categories_hit.contains(&ProtocolCategory::Lst) && has_mint_or_burn(primitives) {
        let direction = direction_for_category(signals, ProtocolCategory::Lst);
        push_directional(
            &mut intents,
            RegistryIntent::LstInteraction,
            direction,
            CONFIDENCE_LOW,
        );
    }
    if signals.categories_hit.contains(&ProtocolCategory::Lending) {
        let direction = direction_for_category(signals, ProtocolCategory::Lending);
        push_directional(
            &mut intents,
            RegistryIntent::LendingInteraction,
            direction,
            CONFIDENCE_MEDIUM,
        );
    }
    if signals.categories_hit.contains(&ProtocolCategory::Perps) {
        intents.push(RegistryIntentScore {
            intent: RegistryIntent::PerpsInteraction,
            confidence: CONFIDENCE_MEDIUM,
        });
    }

    // Routing (aggregator dominates).
    if has_exchange(primitives) {
        match signals.routing {
            Some(RoutingType::Aggregator) => intents.push(RegistryIntentScore {
                intent: RegistryIntent::AggregatorRouted,
                confidence: CONFIDENCE_HIGH,
            }),
            Some(RoutingType::DirectDex) => intents.push(RegistryIntentScore {
                intent: RegistryIntent::DexRouted,
                confidence: CONFIDENCE_MEDIUM,
            }),
            None => {}
        }
    }

    intents
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use alloy_primitives::{Address, U256};

    use crate::{
        engine::{AssetId, MovementSource, Primitive, PrimitiveKind, Transfer, TransferRef},
        registry::ProtocolCategory,
        registry_intent::{
            CategoryFlow, CounterpartyCategory, Direction, EnrichedCounterparty, RegistryIntent,
            RegistrySignals, RoutingType, CONFIDENCE_HIGH,
        },
        semantic::CounterpartyRole,
    };

    use super::detect_registry_intents;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    #[test]
    fn aggregator_dominates_dex_routed() {
        let mut categories_hit = HashSet::new();
        categories_hit.insert(ProtocolCategory::Aggregator);
        categories_hit.insert(ProtocolCategory::DexRouter);

        let signals = RegistrySignals {
            categories_hit,
            category_flows: HashMap::new(),
            dominant_category: None,
            category_transitions: HashSet::new(),
            routing: Some(RoutingType::Aggregator),
            counterparties: vec![EnrichedCounterparty {
                address: addr(9),
                category: CounterpartyCategory::Known(ProtocolCategory::Aggregator),
                protocol_name: Some("1inch".to_string()),
                contract_label: None,
                role: CounterpartyRole::Relay,
                direction: Direction::Out,
            }],
        };

        let primitives = vec![Primitive {
            kind: PrimitiveKind::Exchange,
            involved_addresses: vec![],
            involved_assets: vec![],
            transfer_refs: vec![TransferRef(0)],
            execution_order: Some(0),
            involved_external_addresses: vec![],
        }];

        let intents =
            detect_registry_intents(&signals, &[], &primitives, addr(1), &HashMap::new());
        assert!(intents.iter().any(|i| matches!(
            i,
            crate::registry_intent::RegistryIntentScore {
                intent: RegistryIntent::AggregatorRouted,
                confidence
            } if (*confidence - CONFIDENCE_HIGH).abs() < f32::EPSILON
        )));
        assert!(
            !intents
                .iter()
                .any(|i| matches!(i.intent, RegistryIntent::DexRouted))
        );
    }

    #[test]
    fn zero_direction_skips_directional_intents() {
        let mut categories_hit = HashSet::new();
        categories_hit.insert(ProtocolCategory::Bridge);
        let mut category_flows = HashMap::new();
        category_flows.insert(ProtocolCategory::Bridge, CategoryFlow::default());
        let signals = RegistrySignals {
            categories_hit,
            category_flows,
            dominant_category: None,
            category_transitions: HashSet::new(),
            routing: None,
            counterparties: vec![],
        };
        let intents = detect_registry_intents(&signals, &[], &[], addr(1), &HashMap::new());
        assert!(
            !intents
                .iter()
                .any(|i| matches!(i.intent, RegistryIntent::BridgeInteraction(_)))
        );
    }

    #[test]
    fn nft_trade_requires_counterflow_and_marketplace() {
        let mut categories_hit = HashSet::new();
        categories_hit.insert(ProtocolCategory::NftMarketplace);
        let signals = RegistrySignals {
            categories_hit,
            category_flows: HashMap::new(),
            dominant_category: None,
            category_transitions: HashSet::new(),
            routing: None,
            counterparties: vec![],
        };
        let user = addr(1);
        let market = addr(2);
        let nft = addr(3);
        let usdc = addr(4);

        let transfers = vec![
            Transfer {
                transfer_id: 1,
                from: market,
                to: user,
                asset: AssetId::Nft(nft, U256::from(1u64)),
                amount: U256::from(1u64),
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
                transfer_id: 2,
                from: user,
                to: market,
                asset: AssetId::Erc20(usdc),
                amount: U256::from(2_000_000u64), // 2 USDC with 6 decimals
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

        let mut price_map = HashMap::new();
        price_map.insert(AssetId::Erc20(usdc), (1.0, 6));

        let intents = detect_registry_intents(&signals, &transfers, &[], user, &price_map);
        assert!(
            intents
                .iter()
                .any(|i| matches!(i.intent, RegistryIntent::NftTrade)),
            "expected nft trade intent"
        );
    }
}
