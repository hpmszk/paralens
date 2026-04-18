//! Layer 6A — Economic summary builder (registry-free).
//!
//! Builds EconomicSummary from flow, economic context, and optional transfers.

use std::collections::{HashMap, HashSet};

use alloy_primitives::Address;

use crate::engine::{AssetId, AssetSortKey, FlowState, PrimitiveKind, Transfer};

use super::economic::{capital_cycle, cycle_assets, EconomicContext};
use super::signals::is_protocol_fee_candidate;
use super::types::{CounterpartyRole, EconomicSummary, SemanticStrategy};

/// Build economic summary from flow, economic context, strategy, and optional transfers.
pub fn build_economic_summary(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
    semantic_strategy: Option<SemanticStrategy>,
    transfers: Option<&[Transfer]>,
) -> EconomicSummary {
    let value_conserved = flow.conservation_warnings.is_empty();

    let counterparty_roles = infer_counterparty_roles(flow, ctx);

    let asset_conversion_paths = build_asset_conversion_paths(ctx);

    let (asset_transformation, primary_recipient) =
        infer_asset_transformation_and_recipient(flow, ctx, semantic_strategy);

    let initiator_net_delta: HashMap<AssetId, alloy_primitives::I256> = ctx
        .token_deltas
        .get(&ctx.initiator)
        .map(|m| m.iter().map(|(&k, &v)| (k, v)).collect())
        .unwrap_or_default();

    let supply_changes = transfers
        .map(|txfers| compute_supply_changes(ctx, txfers))
        .unwrap_or_default();

    EconomicSummary {
        capital_cycle: capital_cycle(ctx),
        cycle_assets: cycle_assets(ctx),
        value_conserved,
        asset_conversion_paths,
        asset_transformation,
        primary_recipient,
        counterparty_roles,
        initiator_net_delta,
        supply_changes,
    }
}

fn infer_counterparty_roles(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
) -> Vec<(Address, CounterpartyRole)> {
    let mint_recipients: HashSet<Address> = ctx.mints.iter().map(|m| m.recipient).collect();
    let burn_sources: HashSet<Address> = ctx.burns.iter().map(|b| b.from).collect();
    let token_contract_addrs: HashSet<Address> =
        mint_recipients.union(&burn_sources).copied().collect();

    let counterparty_addrs: HashSet<Address> = flow
        .per_address_asset
        .keys()
        .filter(|(addr, _)| *addr != Address::ZERO && *addr != ctx.initiator)
        .map(|(addr, _)| *addr)
        .collect();

    let mut roles: Vec<(Address, CounterpartyRole)> = Vec::new();
    for addr in counterparty_addrs {
        let any_positive = flow
            .per_address_asset
            .iter()
            .filter(|((a, _), _)| *a == addr)
            .any(|(_, e)| e.net > alloy_primitives::I256::ZERO);
        let any_negative = flow
            .per_address_asset
            .iter()
            .filter(|((a, _), _)| *a == addr)
            .any(|(_, e)| e.net < alloy_primitives::I256::ZERO);

        let proposer_native_in = ctx.block_miner == Some(addr)
            && flow
                .per_address_asset
                .iter()
                .any(|((a, asset), e)| {
                    *a == addr && *asset == AssetId::NativeEth && e.net > alloy_primitives::I256::ZERO
                });

        let role = if proposer_native_in {
            CounterpartyRole::BlockProposer
        } else if is_protocol_fee_candidate(flow, ctx.primitives, addr) {
            CounterpartyRole::ProtocolFee
        } else if token_contract_addrs.contains(&addr) {
            CounterpartyRole::TokenContract
        } else if !any_positive && !any_negative {
            CounterpartyRole::Relay
        } else if any_positive && !any_negative {
            CounterpartyRole::Recipient
        } else if any_negative && !any_positive {
            CounterpartyRole::Source
        } else {
            CounterpartyRole::Transformer
        };
        roles.push((addr, role));
    }
    roles.sort_by_key(|(a, _)| a.0);
    roles
}

fn build_asset_conversion_paths(ctx: &EconomicContext<'_>) -> Vec<(AssetId, AssetId)> {
    let mut paths: HashSet<(AssetId, AssetId)> = HashSet::new();

    for p in ctx
        .primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
    {
        let assets: Vec<AssetId> = p.involved_assets.iter().copied().collect();
        for i in 0..assets.len() {
            for j in (i + 1)..assets.len() {
                paths.insert((assets[i], assets[j]));
                paths.insert((assets[j], assets[i]));
            }
        }
    }

    for m in &ctx.mints {
        for (_, deltas) in &ctx.token_deltas {
            for (asset, net) in deltas {
                if *net < alloy_primitives::I256::ZERO {
                    paths.insert((*asset, m.asset));
                }
            }
        }
    }

    for b in &ctx.burns {
        for (_, deltas) in &ctx.token_deltas {
            for (asset, net) in deltas {
                if *net > alloy_primitives::I256::ZERO {
                    paths.insert((b.asset, *asset));
                }
            }
        }
    }

    let mut out: Vec<(AssetId, AssetId)> = paths.into_iter().collect();
    out.sort_by_key(|(a, b)| {
        (
            AssetSortKey::from_asset(a),
            AssetSortKey::from_asset(b),
        )
    });
    out
}

fn infer_asset_transformation_and_recipient(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
    strategy: Option<SemanticStrategy>,
) -> (Option<(AssetId, AssetId)>, Option<Address>) {
    if strategy != Some(SemanticStrategy::OneSidedOutflow) {
        return (None, None);
    }

    let initiator_nets = match ctx.token_deltas.get(&ctx.initiator) {
        Some(n) => n,
        None => return (None, None),
    };

    let negative_assets: Vec<AssetId> = initiator_nets
        .iter()
        .filter(|(_, n)| **n < alloy_primitives::I256::ZERO)
        .map(|(a, _)| *a)
        .collect();
    if negative_assets.len() != 1 {
        return (None, None);
    }
    let from_asset = negative_assets[0];

    let minted_assets: Vec<AssetId> = ctx.mints.iter().map(|m| m.asset).collect();
    let to_asset = match minted_assets.into_iter().next() {
        Some(a) => a,
        None => return (None, None),
    };
    let transformation = Some((from_asset, to_asset));

    let primary_recipient = primary_recipient_from_flow(flow, ctx.initiator, to_asset);
    (transformation, primary_recipient)
}

fn primary_recipient_from_flow(
    flow: &FlowState,
    initiator: Address,
    asset: AssetId,
) -> Option<Address> {
    let candidates: Vec<Address> = flow
        .per_address_asset
        .iter()
        .filter(|((addr, a), e)| {
            *addr != initiator
                && *addr != Address::ZERO
                && *a == asset
                && e.net > alloy_primitives::I256::ZERO
        })
        .map(|((addr, _), _)| *addr)
        .collect();
    if candidates.len() == 1 {
        Some(candidates[0])
    } else {
        None
    }
}

fn compute_supply_changes(
    ctx: &EconomicContext<'_>,
    transfers: &[Transfer],
) -> HashMap<AssetId, alloy_primitives::I256> {
    let mut delta: HashMap<AssetId, alloy_primitives::I256> = HashMap::new();

    for p in ctx.primitives.iter() {
        match p.kind {
            PrimitiveKind::Mint => {
                for r in &p.transfer_refs {
                    if let Some(t) = transfers.get(r.0) {
                        let amt = alloy_primitives::I256::from_raw(t.amount);
                        *delta.entry(t.asset).or_insert(alloy_primitives::I256::ZERO) += amt;
                    }
                }
            }
            PrimitiveKind::Burn => {
                for r in &p.transfer_refs {
                    if let Some(t) = transfers.get(r.0) {
                        let amt = alloy_primitives::I256::from_raw(t.amount);
                        *delta.entry(t.asset).or_insert(alloy_primitives::I256::ZERO) -= amt;
                    }
                }
            }
            _ => {}
        }
    }
    delta
}
