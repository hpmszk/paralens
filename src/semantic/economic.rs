//! Layer 6A — Economic context (label-free).
//!
//! Builds [`EconomicContext`] from flow invariants: token deltas, mint/burn semantics,
//! [`PrimitiveKind`], and flow topology. No address labels or registry.
//!
//! Semantic strategy classification lives in the L6 scorer path; this module only supplies
//! shared helpers (e.g. capital-cycle signals) for narratives and enrichment.
//!
//! Labels are used only in Layer 6B (actor attribution) to answer "who did this?", not "what happened?".

use ahash::AHashMap;
use alloy_primitives::{Address, I256};

use crate::engine::{AssetId, AssetSortKey, FlowState, Primitive, PrimitiveKind};

/// One mint event: recipient and asset. Derived from PrimitiveKind::Mint + flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MintEvent {
    pub recipient: Address,
    pub asset: AssetId,
}

/// One burn event: source address and asset. Derived from PrimitiveKind::Burn + flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnEvent {
    pub from: Address,
    pub asset: AssetId,
}

/// Label-free context derived from flow and primitives.
///
/// Built only from flow state and primitives; no registry or address labels.
#[derive(Clone, Debug)]
pub struct EconomicContext<'a> {
    /// Primary primitive kind for the tx (first non-Unclassified by execution order).
    pub primary_primitive: PrimitiveKind,
    /// All primitives in the tx (for topology: exchange count, mint/burn presence, etc.).
    pub primitives: &'a [Primitive],
    /// Net token deltas per address: `address -> (asset -> net)`.
    pub token_deltas: AHashMap<Address, AHashMap<AssetId, I256>>,
    /// Mint events (recipient, asset) derived from Mint primitives.
    pub mints: Vec<MintEvent>,
    /// Burn events (from, asset) derived from Burn primitives.
    pub burns: Vec<BurnEvent>,
    /// Primary economic actor for this context: typically [`crate::actor::TransactionRoles::scoring_actor`]
    /// from Layer 6 classification, not necessarily raw `tx.from`.
    pub initiator: Address,
    /// Block proposer / fee recipient (from block header when available).
    pub block_miner: Option<Address>,
}

/// Build label-free economic context from flow and primitives. No registry required.
/// Token deltas per (address, asset) net. Grouped by address. Label-free.
fn token_deltas_by_address(flow: &FlowState) -> AHashMap<Address, AHashMap<AssetId, I256>> {
    let mut by_addr: AHashMap<Address, AHashMap<AssetId, I256>> = AHashMap::new();
    for ((addr, asset), entry) in &flow.per_address_asset {
        if entry.net == I256::ZERO {
            continue;
        }
        by_addr.entry(*addr).or_default().insert(*asset, entry.net);
    }
    by_addr
}

pub fn build_economic_context<'a>(
    flow: &'a FlowState,
    primitives: &'a [Primitive],
    initiator: Address,
    block_miner: Option<Address>,
) -> EconomicContext<'a> {
    build_economic_context_with_token_deltas(
        flow,
        primitives,
        initiator,
        block_miner,
        token_deltas_by_address(flow),
    )
}

/// Same as [`build_economic_context`] but reuses precomputed `token_deltas` (one flow scan).
pub(crate) fn build_economic_context_with_token_deltas<'a>(
    _flow: &'a FlowState,
    primitives: &'a [Primitive],
    initiator: Address,
    block_miner: Option<Address>,
    token_deltas: AHashMap<Address, AHashMap<AssetId, I256>>,
) -> EconomicContext<'a> {
    // Mint: involved_addresses = [ZERO, recipient]; only emit event for actual recipient (exclude ZERO).
    let mints = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .flat_map(|p| {
            p.involved_addresses
                .iter()
                .filter(|addr| **addr != Address::ZERO)
                .filter_map(|&addr| {
                    p.involved_assets.first().copied().map(|asset| MintEvent {
                        recipient: addr,
                        asset,
                    })
                })
        })
        .collect();
    // Burn: involved_addresses = [sender, ZERO]; only emit event for actual sender (exclude ZERO).
    let burns = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .flat_map(|p| {
            p.involved_addresses
                .iter()
                .filter(|addr| **addr != Address::ZERO)
                .filter_map(|&addr| {
                    p.involved_assets
                        .first()
                        .copied()
                        .map(|asset| BurnEvent { from: addr, asset })
                })
        })
        .collect();
    let primary_primitive = primary_primitive_kind(primitives);
    EconomicContext {
        primary_primitive,
        primitives,
        token_deltas,
        mints,
        burns,
        initiator,
        block_miner,
    }
}

fn primary_primitive_kind(primitives: &[Primitive]) -> PrimitiveKind {
    let mut ordered: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind != PrimitiveKind::Unclassified)
        .collect();
    ordered.sort_by_cached_key(|p| p.execution_order.unwrap_or(u32::MAX));
    ordered
        .first()
        .map(|p| p.kind)
        .unwrap_or(PrimitiveKind::Unclassified)
}

/// Initiator has at least one RoundTripSameAsset primitive where initiator is involved.
pub fn initiator_has_round_trip(ctx: &EconomicContext<'_>) -> bool {
    ctx.primitives.iter().any(|p| {
        p.kind == PrimitiveKind::RoundTripSameAsset && p.involved_addresses.contains(&ctx.initiator)
    })
}

/// Initiator net delta is zero in all assets (e.g. flash arbitrage).
pub fn initiator_net_near_zero(ctx: &EconomicContext<'_>) -> bool {
    // token_deltas_by_address stores only non-zero entries, so "near zero in all assets"
    // means the initiator has no net entries at all.
    !ctx.token_deltas.contains_key(&ctx.initiator)
}

/// True when initiator has round-trip same asset and net ≈ 0 (capital cycle).
pub fn capital_cycle(ctx: &EconomicContext<'_>) -> bool {
    initiator_has_round_trip(ctx) && initiator_net_near_zero(ctx)
}

/// Assets involved in round-trip (from RoundTripSameAsset primitives involving initiator).
pub fn cycle_assets(ctx: &EconomicContext<'_>) -> Vec<AssetId> {
    use std::collections::HashSet;
    let mut assets: HashSet<AssetId> = HashSet::new();
    for p in ctx
        .primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
    {
        if p.involved_addresses.contains(&ctx.initiator) {
            for a in &p.involved_assets {
                assets.insert(*a);
            }
        }
    }
    let mut out: Vec<AssetId> = assets.into_iter().collect();
    out.sort_by_key(|a| AssetSortKey::from_asset(a));
    out
}
