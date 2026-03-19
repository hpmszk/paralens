use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, U256};

use crate::engine::{AssetId, FlowState, Primitive, Transfer};
use crate::pnl::price::{constants as price_constants, stablecoin};
use crate::pnl::types::TransactionPnL;
use crate::registry::{ProtocolCategory, ProtocolInfo, ProtocolRegistry};
use crate::semantic::{CounterpartyRole, SemanticClassification};

use super::rules::detect_registry_intents;
use super::{
    direction_from_flow, CategoryFlow, CounterpartyCategory, EnrichedCounterparty,
    RegistryIntentOutput, RegistryMeta, RegistrySignals, RoutingType,
};

const CATEGORY_PRIORITY: [ProtocolCategory; 9] = [
    ProtocolCategory::CexWallet,
    ProtocolCategory::Bridge,
    ProtocolCategory::NftMarketplace,
    ProtocolCategory::Perps,
    ProtocolCategory::Lending,
    ProtocolCategory::Vault,
    ProtocolCategory::Lst,
    ProtocolCategory::Aggregator,
    ProtocolCategory::DexRouter,
];

fn category_rank(category: ProtocolCategory) -> usize {
    CATEGORY_PRIORITY
        .iter()
        .position(|c| *c == category)
        .unwrap_or(usize::MAX)
}

fn pick_higher_priority_category(a: ProtocolCategory, b: ProtocolCategory) -> ProtocolCategory {
    if category_rank(a) <= category_rank(b) {
        a
    } else {
        b
    }
}

fn amount_to_f64(amount: &U256, decimals: u8) -> f64 {
    let raw = amount.to::<u128>() as f64;
    raw / 10_f64.powi(decimals as i32)
}

fn safe_value_usd(
    asset: &AssetId,
    amount: &U256,
    price_map: &HashMap<AssetId, (f64, u8)>,
) -> Option<f64> {
    // 1) L7-derived price map when available.
    if let Some((price, decimals)) = price_map.get(asset) {
        return Some(amount_to_f64(amount, *decimals) * *price);
    }

    match asset {
        // 2) Stablecoins are treated as 1:1 USD.
        AssetId::Erc20(token) if stablecoin::is_stablecoin(*token) => {
            let decimals = price_constants::KNOWN_DECIMALS
                .get(token)
                .copied()
                .unwrap_or(18);
            Some(amount_to_f64(amount, decimals))
        }
        // 3) No known value source => ignored for value-based signals.
        _ => None,
    }
}

fn category_from_info(info: Option<&ProtocolInfo>) -> CounterpartyCategory {
    match info {
        Some(i) => CounterpartyCategory::Known(i.category),
        None => CounterpartyCategory::Unknown,
    }
}

fn role_by_address(semantic: &SemanticClassification) -> HashMap<Address, CounterpartyRole> {
    semantic
        .economic_summary
        .counterparty_roles
        .iter()
        .copied()
        .collect()
}

fn transfer_category(
    transfer: &Transfer,
    registry: &dyn ProtocolRegistry,
    initiator: Address,
) -> Option<ProtocolCategory> {
    let from_cat = if transfer.from != initiator {
        registry.lookup_protocol(&transfer.from).map(|i| i.category)
    } else {
        None
    };
    let to_cat = if transfer.to != initiator {
        registry.lookup_protocol(&transfer.to).map(|i| i.category)
    } else {
        None
    };
    match (from_cat, to_cat) {
        (Some(a), Some(b)) => Some(pick_higher_priority_category(a, b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn price_map_from_pnl(pnl: Option<&TransactionPnL>) -> HashMap<AssetId, (f64, u8)> {
    pnl.map(|p| {
        p.per_asset_net
            .iter()
            .filter(|a| a.price_used > 0.0)
            .map(|a| (a.asset, (a.price_used, a.decimals)))
            .collect()
    })
    .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
pub fn compute_registry_intent(
    registry: &dyn ProtocolRegistry,
    transfers: &[Transfer],
    _flow: &FlowState,
    initiator: Address,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    pnl: Option<&TransactionPnL>,
) -> RegistryIntentOutput {
    let mut categories_hit: HashSet<ProtocolCategory> = HashSet::new();
    let mut category_flows: HashMap<ProtocolCategory, CategoryFlow> = HashMap::new();
    let mut address_flows: HashMap<Address, CategoryFlow> = HashMap::new();

    let price_map = price_map_from_pnl(pnl);
    let roles = role_by_address(semantic);

    // 1) Address scan and value-aware category flows.
    let mut all_addresses: HashSet<Address> = HashSet::new();
    for transfer in transfers {
        if transfer.from == transfer.to {
            continue;
        }
        all_addresses.insert(transfer.from);
        all_addresses.insert(transfer.to);

        let maybe_value = safe_value_usd(&transfer.asset, &transfer.amount, &price_map);
        let Some(value_usd) = maybe_value else {
            continue;
        };
        if transfer.from == initiator {
            if let Some(info) = registry.lookup_protocol(&transfer.to) {
                categories_hit.insert(info.category);
                let entry = category_flows.entry(info.category).or_default();
                entry.outflow_usd += value_usd;
            }
            let entry = address_flows.entry(transfer.to).or_default();
            entry.outflow_usd += value_usd;
        } else if transfer.to == initiator {
            if let Some(info) = registry.lookup_protocol(&transfer.from) {
                categories_hit.insert(info.category);
                let entry = category_flows.entry(info.category).or_default();
                entry.inflow_usd += value_usd;
            }
            let entry = address_flows.entry(transfer.from).or_default();
            entry.inflow_usd += value_usd;
        }
    }

    // 2) Build enriched counterparties.
    let mut counterparties: Vec<EnrichedCounterparty> = all_addresses
        .into_iter()
        .filter(|a| *a != initiator)
        .map(|address| {
            let info = registry.lookup_protocol(&address);
            let category = category_from_info(info.as_ref());
            let flow = address_flows.get(&address).copied().unwrap_or_default();
            EnrichedCounterparty {
                address,
                category,
                protocol_name: info.as_ref().map(|i| i.name.clone()),
                contract_label: info.as_ref().and_then(|i| i.contract_label.clone()),
                role: roles.get(&address).copied().unwrap_or(CounterpartyRole::Relay),
                direction: direction_from_flow(&flow),
            }
        })
        .collect();
    counterparties.sort_by_key(|c| c.address.0);

    // 3) Transition tracking: strict execution order only.
    let mut sorted_transfers: Vec<&Transfer> = transfers.iter().collect();
    sorted_transfers.sort_by_key(|t| t.execution_index);
    let mut category_transitions: HashSet<(ProtocolCategory, ProtocolCategory)> = HashSet::new();
    for pair in sorted_transfers.windows(2) {
        let from_cat = transfer_category(pair[0], registry, initiator);
        let to_cat = transfer_category(pair[1], registry, initiator);
        if let (Some(from), Some(to)) = (from_cat, to_cat) {
            if from != to {
                category_transitions.insert((from, to));
            }
        }
    }

    // 4) Dominant category by value.
    let dominant_category = category_flows
        .iter()
        .max_by(|(_, a), (_, b)| a.total_usd().total_cmp(&b.total_usd()))
        .map(|(category, _)| *category);

    let routing = if categories_hit.contains(&ProtocolCategory::Aggregator) {
        Some(RoutingType::Aggregator)
    } else if categories_hit.contains(&ProtocolCategory::DexRouter) {
        Some(RoutingType::DirectDex)
    } else {
        None
    };

    let signals = RegistrySignals {
        categories_hit,
        category_flows,
        dominant_category,
        category_transitions,
        routing,
        counterparties,
    };

    let intents = detect_registry_intents(&signals, transfers, primitives, initiator, &price_map);

    let registry_meta = RegistryMeta {
        version: registry.registry_version(),
        hash: registry.registry_hash(),
        address_count: registry.registry_address_count(),
    };

    RegistryIntentOutput {
        signals,
        intents,
        registry_meta,
    }
}
