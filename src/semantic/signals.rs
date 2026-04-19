//! SCORE v2 — Shared signal primitives for strategy scoring.
//!
//! All strategy scorers call these pure functions over `ScoringContext`.
//! No logic duplication inside scorers. Every signal is independently testable.

use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind, Transfer};
use crate::stratergy_topology::StructuralRegime;

use super::types::CapitalSourceKind;

/// Layer 6.5 deterministic semantic evidence used to separate lookalike patterns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtocolSemanticEvidence {
    /// Burn exists and includes a non-initiator address (borrower/protocol side).
    pub burn_from_non_initiator: bool,
    /// Burn exists and includes initiator (typical repay/redeem/withdraw side).
    pub burn_from_initiator: bool,
    /// At least one asset is both minted-to-initiator and burned-from-initiator in same tx.
    pub mint_burn_same_asset_initiator: bool,
    /// Composite redeem-like shape: initiator burn + same-asset mint/burn + exchange + round-trip.
    pub redeem_like_burn_pattern: bool,
    /// Composite liquidation-like shape: non-initiator burn + exchange.
    pub liquidation_like_pattern: bool,
    /// Strong liquidation shape: non-initiator burn is linked to initiator debt-side asset flow.
    pub liquidation_asset_linked_to_initiator: bool,
    /// Transfer-backed flash evidence: same counterparty lends to and is repaid by initiator.
    pub lender_paired_flash: bool,
    /// Protocol-level liquidation call marker (ABI/event-informed when available).
    pub liquidation_call_detected: bool,
    /// Debt close signal (e.g. borrower debt burn or equivalent).
    pub debt_close_detected: bool,
    /// Collateral seizure signal (initiator receives value while debt side closes).
    pub collateral_seizure_detected: bool,
    /// Weighted confidence score in basis points (0..=100).
    pub liquidation_confidence_bps: u16,
    /// Structural liquidation candidate (not protocol-confirmed).
    pub liquidation_candidate: bool,
}

/// Layer 6.0 protocol-agnostic shape evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructuralEvidence {
    pub has_round_trip: bool,
    pub has_exchange: bool,
    pub has_multi_exchange: bool,
    pub has_mint: bool,
    pub has_burn: bool,
    pub initiator_net_positive_count: usize,
    pub initiator_net_negative_count: usize,
}

/// USD price hints for address-role classification (optional; empty ⇒ no USD-based ProfitActor).
#[derive(Clone, Debug, Default)]
pub struct PriceHintContext {
    /// Per-asset whole-token USD price and token decimals (same convention as [`super::types::L7Hints`]).
    pub asset_prices: HashMap<AssetId, (f64, u8)>,
}

/// Pre-computed primitive counts to avoid repeated iteration.
#[derive(Clone, Debug, Default)]
pub struct PrimitiveCounts {
    pub exchange: usize,
    pub mint: usize,
    pub burn: usize,
    pub round_trip: usize,
    pub single_asset_inflow: usize,
    pub single_asset_outflow: usize,
    pub multi_asset_inflow: usize,
    pub multi_asset_outflow: usize,
    pub unclassified: usize,
}

impl PrimitiveCounts {
    pub fn from_primitives(primitives: &[Primitive]) -> Self {
        let mut counts = Self::default();
        for p in primitives {
            match p.kind {
                PrimitiveKind::Exchange => counts.exchange += 1,
                PrimitiveKind::Mint => counts.mint += 1,
                PrimitiveKind::Burn => counts.burn += 1,
                PrimitiveKind::RoundTripSameAsset => counts.round_trip += 1,
                PrimitiveKind::SingleAssetInflow => counts.single_asset_inflow += 1,
                PrimitiveKind::SingleAssetOutflow => counts.single_asset_outflow += 1,
                PrimitiveKind::MultiAssetInflow => counts.multi_asset_inflow += 1,
                PrimitiveKind::MultiAssetOutflow => counts.multi_asset_outflow += 1,
                PrimitiveKind::Unclassified => counts.unclassified += 1,
            }
        }
        counts
    }
}

/// Scoring context: all data a scorer needs. Built once per transaction.
#[derive(Clone, Debug)]
pub struct ScoringContext<'a> {
    pub flow: &'a FlowState,
    pub primitives: &'a [Primitive],
    pub transfers: &'a [Transfer],
    pub initiator: Address,
    pub user_boundary: Address,
    pub structural_regime: StructuralRegime,
    pub initiator_deltas: HashMap<AssetId, I256>,
    pub user_boundary_deltas: HashMap<AssetId, I256>,
    pub counts: PrimitiveCounts,
    pub structural: StructuralEvidence,
    pub evidence: ProtocolSemanticEvidence,
    /// Best-effort surplus holder on a cyclic multi-exchange route (excludes typical one-leg pool books).
    pub profit_actor: Option<Address>,
}

impl<'a> ScoringContext<'a> {
    pub fn new(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        initiator: Address,
        user_boundary: Address,
        structural_regime: StructuralRegime,
    ) -> Self {
        let profit_actor = infer_profit_actor_address(flow, primitives, initiator);
        Self::from_parts(
            flow,
            primitives,
            transfers,
            initiator,
            user_boundary,
            structural_regime,
            profit_actor,
        )
    }

    /// Scoring context using canonical [`crate::actor::TransactionRoles`] (single profit_actor source).
    pub fn new_with_transaction_roles(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        scoring_actor: Address,
        user_boundary: Address,
        structural_regime: StructuralRegime,
        roles: &crate::actor::TransactionRoles,
    ) -> Self {
        Self::from_parts(
            flow,
            primitives,
            transfers,
            scoring_actor,
            user_boundary,
            structural_regime,
            roles.profit_actor,
        )
    }

    fn from_parts(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        initiator: Address,
        user_boundary: Address,
        structural_regime: StructuralRegime,
        profit_actor: Option<Address>,
    ) -> Self {
        let mut initiator_deltas = HashMap::new();
        let mut user_boundary_deltas = HashMap::new();
        for ((addr, asset), entry) in &flow.per_address_asset {
            if *addr == initiator && entry.net != I256::ZERO {
                initiator_deltas.insert(*asset, entry.net);
            }
            if *addr == user_boundary && entry.net != I256::ZERO {
                user_boundary_deltas.insert(*asset, entry.net);
            }
        }
        let counts = PrimitiveCounts::from_primitives(primitives);
        let structural = StructuralEvidence {
            has_round_trip: counts.round_trip > 0,
            has_exchange: counts.exchange > 0,
            has_multi_exchange: counts.exchange >= 2,
            has_mint: counts.mint > 0,
            has_burn: counts.burn > 0,
            initiator_net_positive_count: initiator_deltas
                .values()
                .filter(|n| **n > I256::ZERO)
                .count(),
            initiator_net_negative_count: initiator_deltas
                .values()
                .filter(|n| **n < I256::ZERO)
                .count(),
        };
        let evidence = build_protocol_semantic_evidence(
            primitives,
            transfers,
            initiator,
            &initiator_deltas,
            &structural,
            flow,
        );
        Self {
            flow,
            primitives,
            transfers,
            initiator,
            user_boundary,
            structural_regime,
            initiator_deltas,
            user_boundary_deltas,
            counts,
            structural,
            evidence,
            profit_actor,
        }
    }
}

fn build_protocol_semantic_evidence(
    primitives: &[Primitive],
    transfers: &[Transfer],
    initiator: Address,
    initiator_deltas: &HashMap<AssetId, I256>,
    structural: &StructuralEvidence,
    flow: &FlowState,
) -> ProtocolSemanticEvidence {
    let mut minted_to_initiator: HashSet<AssetId> = HashSet::new();
    let mut burned_from_initiator: HashSet<AssetId> = HashSet::new();
    let mut burned_from_non_initiator_assets: HashSet<AssetId> = HashSet::new();
    let mut burn_from_initiator = false;
    let mut burn_from_non_initiator = false;

    for p in primitives {
        match p.kind {
            PrimitiveKind::Mint => {
                if p.involved_addresses.contains(&initiator) {
                    minted_to_initiator.extend(p.involved_assets.iter().copied());
                }
            }
            PrimitiveKind::Burn => {
                if p.involved_addresses.contains(&initiator) {
                    burn_from_initiator = true;
                    burned_from_initiator.extend(p.involved_assets.iter().copied());
                }
                if p.involved_addresses
                    .iter()
                    .any(|a| *a != initiator && *a != Address::ZERO)
                {
                    burn_from_non_initiator = true;
                    burned_from_non_initiator_assets.extend(p.involved_assets.iter().copied());
                }
            }
            _ => {}
        }
    }

    let mint_burn_same_asset_initiator = minted_to_initiator
        .iter()
        .any(|a| burned_from_initiator.contains(a));
    let has_round_trip = structural.has_round_trip;
    let has_exchange = structural.has_exchange;
    let initiator_touched_assets: HashSet<AssetId> = initiator_deltas.keys().copied().collect();
    let liquidation_asset_linked_to_initiator =
        !burned_from_non_initiator_assets.is_disjoint(&initiator_touched_assets);
    let lender_paired_flash = has_lender_paired_flash_transfer(transfers, initiator, flow);
    let exchange_assets: HashSet<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();
    let burned_asset_used_in_exchange =
        !burned_from_non_initiator_assets.is_disjoint(&exchange_assets);

    let has_three_asset_exchange = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::Exchange && p.involved_assets.len() >= 3);

    // ABI/event-level evidence is not always available in this layer; synthesize
    // a strong protocol-like marker from high-confidence liquidation structure.
    let liquidation_call_detected = burn_from_non_initiator
        && liquidation_asset_linked_to_initiator
        && has_exchange
        && (!burned_asset_used_in_exchange || has_three_asset_exchange);
    // Guard LP-removal-like patterns (burned asset reused in 2-asset exchange), while
    // still allowing richer liquidation shapes where debt flows appear in broader exchanges.
    let debt_close_detected = burn_from_non_initiator
        && liquidation_asset_linked_to_initiator
        && (!burned_asset_used_in_exchange || has_three_asset_exchange);
    let collateral_seizure_detected = has_exchange && structural.initiator_net_positive_count >= 1;
    let liquidation_candidate = burn_from_non_initiator
        && has_exchange
        && liquidation_asset_linked_to_initiator
        && (!burned_asset_used_in_exchange || has_three_asset_exchange);

    // Weighted confidence: protocol semantics dominate; structural hints are supportive.
    let mut liquidation_confidence_bps: u16 = 0;
    if liquidation_call_detected {
        liquidation_confidence_bps += 50;
    }
    if debt_close_detected {
        liquidation_confidence_bps += 30;
    }
    if collateral_seizure_detected {
        liquidation_confidence_bps += 30;
    }
    if burn_from_non_initiator {
        liquidation_confidence_bps += 10;
    }
    if has_exchange {
        liquidation_confidence_bps += 10;
    }
    liquidation_confidence_bps = liquidation_confidence_bps.min(100);

    ProtocolSemanticEvidence {
        burn_from_non_initiator,
        burn_from_initiator,
        mint_burn_same_asset_initiator,
        redeem_like_burn_pattern: burn_from_initiator
            && mint_burn_same_asset_initiator
            && has_round_trip
            && has_exchange,
        liquidation_like_pattern: burn_from_non_initiator
            && has_exchange
            && liquidation_asset_linked_to_initiator,
        liquidation_asset_linked_to_initiator,
        lender_paired_flash,
        liquidation_call_detected,
        debt_close_detected,
        collateral_seizure_detected,
        liquidation_confidence_bps,
        liquidation_candidate,
    }
}

fn has_lender_paired_flash_transfer(
    transfers: &[Transfer],
    initiator: Address,
    flow: &FlowState,
) -> bool {
    // Track (lender, asset) → (total_borrowed, earliest_borrow_index)
    let mut borrows: HashMap<(Address, AssetId), (U256, u32)> = HashMap::new();
    // Track (lender, asset) → (total_repaid, latest_repay_index)
    let mut repays: HashMap<(Address, AssetId), (U256, u32)> = HashMap::new();

    for t in transfers {
        if t.to == initiator && t.from != Address::ZERO {
            let e = borrows
                .entry((t.from, t.asset))
                .or_insert((U256::ZERO, u32::MAX));
            e.0 += t.amount;
            e.1 = e.1.min(t.execution_index);
        }
        if t.from == initiator && t.to != Address::ZERO {
            let e = repays
                .entry((t.to, t.asset))
                .or_insert((U256::ZERO, 0));
            e.0 += t.amount;
            e.1 = e.1.max(t.execution_index);
        }
    }

    borrows
        .into_iter()
        .any(|((lender, asset), (borrowed, borrow_idx))| {
            if borrowed == U256::ZERO {
                return false;
            }
            let repay_match = repays
                .get(&(lender, asset))
                .filter(|(repaid, repay_idx)| *repaid >= borrowed && *repay_idx > borrow_idx);
            let (_, repay_idx) = match repay_match {
                Some(v) => *v,
                None => return false,
            };

            let lender_in_flow = flow
                .per_address_asset
                .iter()
                .any(|((a, _), _)| *a == lender);
            let is_router = lender_in_flow
                && flow
                    .per_address_asset
                    .iter()
                    .filter(|((a, _), _)| *a == lender)
                    .all(|(_, e)| e.net == I256::ZERO);

            if is_router {
                // Net-zero addresses could be routers OR vault-based flash providers
                // (e.g. Balancer vault). Distinguish by execution gap: flash loans have
                // significant activity between borrow and repay, while adjacent routing
                // transfers are nearly consecutive.
                return repay_idx > borrow_idx + 1;
            }
            true
        })
}

// ---------------------------------------------------------------------------
// Primitive counts
// ---------------------------------------------------------------------------

pub fn exchange_count(ctx: &ScoringContext) -> usize {
    ctx.counts.exchange
}

/// Distinct “venues” for economic meta: collapses twin same-pair pool legs (see Layer 5 topology).
pub fn exchange_venue_count_for_meta(ctx: &ScoringContext) -> usize {
    crate::stratergy_topology::collapsed_exchange_count(ctx.primitives, ctx.counts.exchange)
}

pub fn mint_count(ctx: &ScoringContext) -> usize {
    ctx.counts.mint
}

pub fn burn_count(ctx: &ScoringContext) -> usize {
    ctx.counts.burn
}

// ---------------------------------------------------------------------------
// Boolean primitives
// ---------------------------------------------------------------------------

pub fn has_round_trip(ctx: &ScoringContext) -> bool {
    ctx.structural.has_round_trip
}

pub fn has_mint(ctx: &ScoringContext) -> bool {
    ctx.structural.has_mint
}

pub fn has_burn(ctx: &ScoringContext) -> bool {
    ctx.structural.has_burn
}

pub fn has_exchange(ctx: &ScoringContext) -> bool {
    ctx.structural.has_exchange
}

pub fn has_multi_exchange(ctx: &ScoringContext) -> bool {
    ctx.structural.has_multi_exchange
}

/// Exchange route returns to the same asset the initiator started with.
/// Builds a directed asset graph from exchange primitives (pool flow direction)
/// and BFS-checks whether any node can reach itself.
pub fn route_forms_cycle(ctx: &ScoringContext) -> bool {
    route_forms_cycle_from(ctx.flow, ctx.primitives, ctx.initiator)
}

/// Same logic as [`route_forms_cycle`] but without a full [`ScoringContext`].
pub fn route_forms_cycle_from(flow: &FlowState, primitives: &[Primitive], initiator: Address) -> bool {
    let mut adj: HashMap<AssetId, Vec<AssetId>> = HashMap::new();

    for p in primitives {
        if p.kind != PrimitiveKind::Exchange {
            continue;
        }
        let mut candidates: Vec<Address> = p
            .involved_addresses
            .iter()
            .copied()
            .filter(|a| *a != initiator)
            .collect();
        if candidates.is_empty() {
            candidates.extend(p.involved_addresses.iter().copied());
        }

        let mut primitive_added_edge = false;
        for addr in candidates {
            let mut pool_received = Vec::new();
            let mut pool_sent = Vec::new();
            for asset in &p.involved_assets {
                if let Some(entry) = flow.per_address_asset.get(&(addr, *asset)) {
                    if entry.net > I256::ZERO {
                        pool_received.push(*asset);
                    } else if entry.net < I256::ZERO {
                        pool_sent.push(*asset);
                    }
                }
            }
            if !pool_received.is_empty() && !pool_sent.is_empty() {
                for &in_a in &pool_received {
                    for &out_a in &pool_sent {
                        adj.entry(in_a).or_default().push(out_a);
                    }
                }
                primitive_added_edge = true;
                break;
            }
        }
        if !primitive_added_edge && p.involved_assets.len() >= 2 {
            let in_a = p.involved_assets[0];
            let out_a = p.involved_assets[1];
            if in_a != out_a {
                adj.entry(in_a).or_default().push(out_a);
            }
        }
    }

    if adj.is_empty() {
        return false;
    }

    let all_nodes: HashSet<AssetId> = adj
        .keys()
        .chain(adj.values().flatten())
        .copied()
        .collect();

    for start in &all_nodes {
        let mut visited = HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        if let Some(neighbors) = adj.get(start) {
            for n in neighbors {
                queue.push_back(*n);
            }
        }
        while let Some(node) = queue.pop_front() {
            if node == *start {
                return true;
            }
            if visited.insert(node) {
                if let Some(neighbors) = adj.get(&node) {
                    for n in neighbors {
                        queue.push_back(*n);
                    }
                }
            }
        }
    }

    false
}

/// Lightweight protocol-fee sink candidate: only gross in, not an Exchange hub, inflow asset
/// overlaps swap assets (see issues/9.md).
pub fn is_protocol_fee_candidate(
    flow: &FlowState,
    primitives: &[Primitive],
    addr: Address,
) -> bool {
    let only_inflow = flow
        .per_address_asset
        .iter()
        .filter(|((a, _), _)| *a == addr)
        .all(|(_, e)| e.gross_out == U256::ZERO)
        && flow
            .per_address_asset
            .iter()
            .any(|((a, _), e)| *a == addr && e.gross_in > U256::ZERO);
    if !only_inflow {
        return false;
    }
    let in_exchange = primitives.iter().any(|p| {
        p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&addr)
    });
    if in_exchange {
        return false;
    }
    let exchange_assets: HashSet<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();
    flow.per_address_asset.iter().any(|((a, asset), e)| {
        *a == addr && e.gross_in > U256::ZERO && exchange_assets.contains(asset)
    })
}

fn exchange_primitive_involvement_count(primitives: &[Primitive], addr: Address) -> usize {
    primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&addr))
        .count()
}

/// One-leg pool-style book: both send and receive on the same exchange primitive's assets.
fn looks_like_one_leg_pool_book(flow: &FlowState, primitives: &[Primitive], addr: Address) -> bool {
    for p in primitives {
        if p.kind != PrimitiveKind::Exchange || !p.involved_addresses.contains(&addr) {
            continue;
        }
        let mut has_pos = false;
        let mut has_neg = false;
        for asset in &p.involved_assets {
            if let Some(entry) = flow.per_address_asset.get(&(addr, *asset)) {
                if entry.net > I256::ZERO {
                    has_pos = true;
                }
                if entry.net < I256::ZERO {
                    has_neg = true;
                }
            }
        }
        if has_pos && has_neg {
            return true;
        }
    }
    false
}

/// On a cyclic route, the address holding the largest **extractable** positive net on an
/// exchange asset, excluding typical single-leg AMM pool books.
pub fn infer_profit_actor_address(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
) -> Option<Address> {
    if !route_forms_cycle_from(flow, primitives, initiator) {
        return None;
    }
    let exchange_assets: HashSet<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();
    let mut best: Option<(Address, U256)> = None;
    for ((addr, asset), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO || !exchange_assets.contains(asset) {
            continue;
        }
        if entry.net <= I256::ZERO {
            continue;
        }
        if is_protocol_fee_candidate(flow, primitives, *addr) {
            continue;
        }
        let legs = exchange_primitive_involvement_count(primitives, *addr);
        if legs == 1 && looks_like_one_leg_pool_book(flow, primitives, *addr) {
            continue;
        }
        let v = entry.net.unsigned_abs();
        best = Some(match best {
            None => (*addr, v),
            Some((_ba, bu)) if v > bu => (*addr, v),
            Some((ba, bu)) if v == bu && *addr < ba => (*addr, v),
            Some(b) => b,
        });
    }
    best.map(|(a, _)| a)
}

/// True when the effective initiator **or** user boundary shows at least one positive net asset.
pub fn economic_boundary_net_positive(ctx: &ScoringContext) -> bool {
    initiator_net_positive_count(ctx) >= 1 || user_boundary_net_positive_count(ctx) >= 1
}

/// True when any corroborating surplus holder exists (economic boundary or inferred cyclic profit sink).
pub fn surplus_corroboration(ctx: &ScoringContext) -> bool {
    economic_boundary_net_positive(ctx) || ctx.profit_actor.is_some()
}

// ---------------------------------------------------------------------------
// Initiator-scoped flow queries
// ---------------------------------------------------------------------------

/// Number of assets where initiator has net > 0.
pub fn initiator_net_positive_count(ctx: &ScoringContext) -> usize {
    ctx.structural.initiator_net_positive_count
}

/// Number of assets where initiator has net < 0.
pub fn initiator_net_negative_count(ctx: &ScoringContext) -> usize {
    ctx.structural.initiator_net_negative_count
}

/// Initiator receives nothing at all (gross_in == 0 for all assets).
pub fn initiator_gross_in_zero(ctx: &ScoringContext) -> bool {
    ctx.flow
        .per_address_asset
        .iter()
        .filter(|((addr, _), _)| *addr == ctx.initiator)
        .all(|(_, entry)| entry.gross_in == U256::ZERO)
}

/// Distinct assets where initiator has net outflow (net < 0).
pub fn initiator_outflow_asset_count(ctx: &ScoringContext) -> usize {
    initiator_net_negative_count(ctx)
}

/// Distinct assets where initiator has net inflow (net > 0).
pub fn initiator_inflow_asset_count(ctx: &ScoringContext) -> usize {
    initiator_net_positive_count(ctx)
}

pub fn user_boundary_net_positive_count(ctx: &ScoringContext) -> usize {
    ctx.user_boundary_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .count()
}

pub fn user_boundary_net_negative_count(ctx: &ScoringContext) -> usize {
    ctx.user_boundary_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .count()
}

pub fn user_boundary_shows_swap_shape(ctx: &ScoringContext) -> bool {
    user_boundary_net_positive_count(ctx) >= 1 && user_boundary_net_negative_count(ctx) >= 1
}

// ---------------------------------------------------------------------------
// Native ETH predicates
// ---------------------------------------------------------------------------

pub fn native_eth_net_negative_for_initiator(ctx: &ScoringContext) -> bool {
    ctx.initiator_deltas
        .get(&AssetId::NativeEth)
        .map_or(false, |n| *n < I256::ZERO)
}

pub fn native_eth_net_positive_for_initiator(ctx: &ScoringContext) -> bool {
    ctx.initiator_deltas
        .get(&AssetId::NativeEth)
        .map_or(false, |n| *n > I256::ZERO)
}

// ---------------------------------------------------------------------------
// Amount comparison (oracle-free, raw U256)
// ---------------------------------------------------------------------------

/// Compares the initiator's largest positive-net amount vs largest negative-net amount.
/// Returns true when |pos - neg| / max(pos, neg) < bps/10000.
/// Only meaningful for same-decimal-base asset pairs (e.g., ETH/WETH).
/// Cross-decimal pairs will naturally fail since raw amounts differ by orders of magnitude.
pub fn near_equal_raw_amounts(ctx: &ScoringContext, bps: u32) -> bool {
    let max_pos = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    let max_neg = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    match (max_pos, max_neg) {
        (Some(pos), Some(neg)) => {
            let larger = pos.max(neg);
            if larger == U256::ZERO {
                return true;
            }
            let diff = if pos > neg { pos - neg } else { neg - pos };
            // diff * 10000 / larger < bps
            let scaled_diff = diff.saturating_mul(U256::from(10000u64));
            let threshold = larger.saturating_mul(U256::from(bps));
            scaled_diff < threshold
        }
        _ => false,
    }
}

/// Inverse of near_equal: amounts differ by more than `bps` basis points.
/// Used by SpotTrade to confirm price transformation occurred.
pub fn strongly_not_equal_raw_amounts(ctx: &ScoringContext, bps: u32) -> bool {
    let max_pos = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    let max_neg = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    match (max_pos, max_neg) {
        (Some(pos), Some(neg)) => {
            let larger = pos.max(neg);
            if larger == U256::ZERO {
                return false;
            }
            let diff = if pos > neg { pos - neg } else { neg - pos };
            let scaled_diff = diff.saturating_mul(U256::from(10000u64));
            let threshold = larger.saturating_mul(U256::from(bps));
            scaled_diff >= threshold
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Topology
// ---------------------------------------------------------------------------

pub fn topology_is_multi_exchange(ctx: &ScoringContext) -> bool {
    ctx.counts.exchange >= 2
}

// ---------------------------------------------------------------------------
// Derived signals
// ---------------------------------------------------------------------------

/// True flash loan: same asset borrowed and repaid to same counterparty with borrow→repay ordering.
/// Receipt token round-trips (vault deposit/withdraw) are excluded.
pub fn is_true_flash_loan(ctx: &ScoringContext) -> bool {
    if !has_round_trip(ctx) {
        return false;
    }
    // High-assurance requirement: only transfer-backed lender pairing qualifies as flash.
    // A structural round-trip alone is common in routing and vault flows.
    ctx.evidence.lender_paired_flash
}

/// Detect capital source from flash loan evidence.
/// Flash = true flash loan detected (lender-paired borrow→repay).
/// Own = no flash loan evidence (own capital deployed).
pub fn capital_source(ctx: &ScoringContext) -> CapitalSourceKind {
    if is_true_flash_loan(ctx) {
        CapitalSourceKind::Flash
    } else {
        CapitalSourceKind::Own
    }
}

/// Both a mint and an exchange exist in the same transaction.
/// Used as penalty signal for Borrow (pure borrow should not have exchange).
pub fn mint_and_exchange_same_tx(ctx: &ScoringContext) -> bool {
    has_mint(ctx) && has_exchange(ctx)
}

pub fn liquidation_semantic_evidence(ctx: &ScoringContext) -> bool {
    liquidation_protocol_confirmed(ctx)
}

pub fn redeem_like_semantic_evidence(ctx: &ScoringContext) -> bool {
    ctx.evidence.redeem_like_burn_pattern
}

pub fn liquidation_protocol_confidence_bps(ctx: &ScoringContext) -> u16 {
    ctx.evidence.liquidation_confidence_bps
}

pub fn liquidation_protocol_confirmed(ctx: &ScoringContext) -> bool {
    ctx.evidence.liquidation_call_detected
        || (ctx.evidence.debt_close_detected && ctx.evidence.collateral_seizure_detected)
}

pub fn liquidation_candidate_only(ctx: &ScoringContext) -> bool {
    ctx.evidence.liquidation_candidate && !liquidation_protocol_confirmed(ctx)
}

pub fn initiator_has_meaningful_positive_delta(ctx: &ScoringContext, min_abs: U256) -> bool {
    ctx.initiator_deltas
        .values()
        .any(|n| *n > I256::ZERO && n.unsigned_abs() >= min_abs)
}

pub fn contradictory_liquidation_redeem_evidence(ctx: &ScoringContext) -> bool {
    liquidation_semantic_evidence(ctx) && redeem_like_semantic_evidence(ctx)
}

pub fn flash_pair_evidence(ctx: &ScoringContext) -> bool {
    if ctx.evidence.lender_paired_flash {
        return true;
    }
    ctx.primitives.iter().any(|p| {
        p.kind == PrimitiveKind::RoundTripSameAsset && p.involved_addresses.contains(&ctx.initiator)
    })
}

/// Initiator is not involved in any Exchange primitive.
/// Used by LiquidityProvision to confirm the initiator is not trading.
pub fn no_initiator_exchange(ctx: &ScoringContext) -> bool {
    !ctx.primitives
        .iter()
        .any(|p| {
            p.kind == PrimitiveKind::Exchange
                && (p.involved_addresses.contains(&ctx.initiator)
                    || p.involved_addresses.contains(&ctx.user_boundary))
        })
}

/// Delegated routed execution shape:
/// - actor is not directly present in exchange primitives,
/// - transaction spans multiple exchange legs,
/// - user boundary shows swap-like (+/-) net pattern,
/// - surplus appears on the economic boundary (initiator or user boundary) or a cyclic profit sink.
pub fn delegated_multi_venue_route(ctx: &ScoringContext) -> bool {
    no_initiator_exchange(ctx)
        && has_multi_exchange(ctx)
        && user_boundary_shows_swap_shape(ctx)
        && surplus_corroboration(ctx)
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{
        AssetId, FlowEntry, FlowState, MovementSource, Primitive, PrimitiveKind, Transfer,
    };

    use super::*;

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

    fn simple_ctx<'a>(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        initiator: Address,
    ) -> ScoringContext<'a> {
        ScoringContext::new(
            flow,
            primitives,
            transfers,
            initiator,
            initiator,
            crate::stratergy_topology::StructuralRegime::General,
        )
    }

    #[test]
    fn primitive_counts() {
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::Mint, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::RoundTripSameAsset, vec![], vec![], vec![]),
        ];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], addr(1));
        assert_eq!(exchange_count(&ctx), 2);
        assert_eq!(mint_count(&ctx), 1);
        assert_eq!(burn_count(&ctx), 0);
        assert!(has_round_trip(&ctx));
        assert!(has_multi_exchange(&ctx));
        assert!(!has_burn(&ctx));
    }

    #[test]
    fn capital_source_flash_when_lender_pair_evidence() {
        let user = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let transfers = vec![
            Transfer {
                transfer_id: 1,
                from: lender,
                to: user,
                asset: token,
                amount: U256::from(1_000u64),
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
                to: lender,
                asset: token,
                amount: U256::from(1_001u64),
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
        let prims = vec![Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![user, lender],
            vec![token],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &transfers, user);
        assert_eq!(capital_source(&ctx), CapitalSourceKind::Flash);
    }

    #[test]
    fn capital_source_own_when_only_structural_round_trip() {
        let user = addr(1);
        let token = AssetId::Erc20(addr(0xaa));
        let prims = vec![Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![user],
            vec![token],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert_eq!(capital_source(&ctx), CapitalSourceKind::Own);
    }

    #[test]
    fn capital_source_own_without_round_trip() {
        let prims = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![],
            vec![],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], addr(1));
        assert_eq!(capital_source(&ctx), CapitalSourceKind::Own);
    }

    #[test]
    fn initiator_flow_counts() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(50u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(50u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert_eq!(initiator_net_positive_count(&ctx), 1);
        assert_eq!(initiator_net_negative_count(&ctx), 1);
        assert_eq!(initiator_outflow_asset_count(&ctx), 1);
        assert_eq!(initiator_inflow_asset_count(&ctx), 1);
        assert!(!initiator_gross_in_zero(&ctx));
        assert!(native_eth_net_negative_for_initiator(&ctx));
        assert!(!native_eth_net_positive_for_initiator(&ctx));
    }

    #[test]
    fn near_equal_amounts_eth_weth() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(1000u64),
                    net: -I256::from_raw(U256::from(1000u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(1000u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(1000u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(near_equal_raw_amounts(&ctx, 100));
        assert!(!strongly_not_equal_raw_amounts(&ctx, 100));
    }

    #[test]
    fn near_equal_rejects_different_amounts() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(1_000_000u64),
                    net: -I256::from_raw(U256::from(1_000_000u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(50u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(50u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(!near_equal_raw_amounts(&ctx, 100));
        assert!(strongly_not_equal_raw_amounts(&ctx, 1000));
    }

    #[test]
    fn route_cycle_detected() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        // initiator net negative AND positive in same asset = cycle
        let flow = make_flow(vec![(
            (user, a),
            FlowEntry {
                gross_in: U256::from(110u64),
                gross_out: U256::from(100u64),
                net: I256::from_raw(U256::from(10u64)),
            },
        )]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        // Net is positive (10), so a is in the positive set. But it's NOT in the negative set
        // because net > 0. route_forms_cycle checks for same asset in both sets.
        assert!(!route_forms_cycle(&ctx));
    }

    #[test]
    fn route_cycle_with_two_asset_overlap() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        // User has net < 0 in a AND net > 0 in a -- impossible for same asset.
        // But if user has net < 0 in a and net > 0 in b, no cycle.
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(200u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(!route_forms_cycle(&ctx));
    }

    #[test]
    fn no_initiator_exchange_when_not_involved() {
        let user = addr(1);
        let pool = addr(2);
        let prims = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![pool],
            vec![],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(no_initiator_exchange(&ctx));
    }

    #[test]
    fn redeem_like_evidence_detected_for_initiator_mint_burn_cycle() {
        let user = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let prims = vec![
            Primitive::new(
                PrimitiveKind::RoundTripSameAsset,
                vec![user, lender],
                vec![token],
                vec![],
            ),
            Primitive::new(PrimitiveKind::Exchange, vec![user], vec![token], vec![]),
            Primitive::new(
                PrimitiveKind::Mint,
                vec![Address::ZERO, user],
                vec![token],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Burn,
                vec![user, Address::ZERO],
                vec![token],
                vec![],
            ),
        ];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(redeem_like_semantic_evidence(&ctx));
        assert!(!liquidation_semantic_evidence(&ctx));
    }

    #[test]
    fn liquidation_evidence_detected_for_non_initiator_burn_plus_exchange() {
        // True liquidation: debt token burned is NOT used in the exchange.
        // Initiator repays debt (token outflow), receives collateral via exchange,
        // and the borrower's debt receipt token is burned separately.
        // The initiator has a small positive in the debt_token (e.g. aToken credit).
        let user = addr(1);
        let borrower = addr(2);
        let pool = addr(3);
        let collateral = AssetId::Erc20(addr(0xbb));
        let token = AssetId::Erc20(addr(0xaa));
        let debt_token = AssetId::Erc20(addr(0xcc));
        let flow = make_flow(vec![
            (
                (user, token),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, collateral),
                FlowEntry {
                    gross_in: U256::from(120u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(120u64)),
                },
            ),
            (
                (user, debt_token),
                FlowEntry {
                    gross_in: U256::from(10u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(10u64)),
                },
            ),
            (
                (pool, token),
                FlowEntry {
                    gross_in: U256::from(100u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (pool, collateral),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(120u64),
                    net: -I256::from_raw(U256::from(120u64)),
                },
            ),
            (
                (borrower, debt_token),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(80u64),
                    net: -I256::from_raw(U256::from(80u64)),
                },
            ),
        ]);
        let prims = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![user, pool],
                vec![token, collateral],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Burn,
                vec![borrower, Address::ZERO],
                vec![debt_token],
                vec![],
            ),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(liquidation_semantic_evidence(&ctx));
        assert!(!redeem_like_semantic_evidence(&ctx));
    }

    #[test]
    fn lp_removal_burn_not_detected_as_liquidation() {
        // LP removal: burn asset IS used in the exchange — should NOT be liquidation.
        let user = addr(1);
        let borrower = addr(2);
        let pool = addr(3);
        let collateral = AssetId::Erc20(addr(0xbb));
        let token = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            (
                (user, token),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, collateral),
                FlowEntry {
                    gross_in: U256::from(120u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(120u64)),
                },
            ),
            (
                (pool, token),
                FlowEntry {
                    gross_in: U256::from(100u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (pool, collateral),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(120u64),
                    net: -I256::from_raw(U256::from(120u64)),
                },
            ),
            (
                (borrower, token),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(80u64),
                    net: -I256::from_raw(U256::from(80u64)),
                },
            ),
        ]);
        let prims = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![user, pool],
                vec![token, collateral],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Burn,
                vec![borrower, Address::ZERO],
                vec![token], // same asset as exchange — LP removal, not liquidation
                vec![],
            ),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(!liquidation_semantic_evidence(&ctx), "LP removal burn should NOT be liquidation");
    }

    #[test]
    fn liquidation_evidence_rejects_unlinked_burn_asset() {
        let user = addr(1);
        let borrower = addr(2);
        let sold = AssetId::Erc20(addr(0xaa));
        let bought = AssetId::Erc20(addr(0xbb));
        let unrelated_debt = AssetId::Erc20(addr(0xcc));
        let flow = make_flow(vec![
            (
                (user, sold),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, bought),
                FlowEntry {
                    gross_in: U256::from(120u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(120u64)),
                },
            ),
        ]);
        let prims = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![user, addr(9)],
                vec![sold, bought],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Burn,
                vec![borrower, Address::ZERO],
                vec![unrelated_debt],
                vec![],
            ),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(!liquidation_semantic_evidence(&ctx));
    }

    #[test]
    fn flash_pair_evidence_detected_from_transfers() {
        let user = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let transfers = vec![
            Transfer {
                transfer_id: 2,
                from: lender,
                to: user,
                asset: token,
                amount: U256::from(1_000u64),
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
                transfer_id: 3,
                from: user,
                to: lender,
                asset: token,
                amount: U256::from(1_001u64),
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
            Transfer {
                transfer_id: 4,
                from: user,
                to: addr(9),
                asset: AssetId::Erc20(addr(0xbb)),
                amount: U256::from(5u64),
                execution_index: 2,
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
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &[], &transfers, user);
        assert!(flash_pair_evidence(&ctx));
    }

    // -----------------------------------------------------------------------
    // Fix 1: cycle detection from exchange-graph
    // -----------------------------------------------------------------------

    #[test]
    fn route_cycle_detected_from_exchange_graph() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            // Pool1 receives ETH (net > 0), sends USDC (net < 0)
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            // Pool2 receives USDC (net > 0), sends ETH (net < 0)
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(110u64), net: -I256::from_raw(U256::from(110u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(route_forms_cycle(&ctx));
    }

    #[test]
    fn route_no_cycle_single_exchange() {
        let user = addr(1);
        let pool = addr(2);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((pool, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool], vec![eth, usdc], vec![]),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(!route_forms_cycle(&ctx));
    }

    #[test]
    fn route_no_cycle_multi_hop_linear() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let c = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((pool1, a), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, b), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, b), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, c), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(300u64), net: -I256::from_raw(U256::from(300u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![a, b], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![b, c], vec![]),
        ];
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(!route_forms_cycle(&ctx));
    }

    // -----------------------------------------------------------------------
    // Fix 3: flash loan ordering + router exclusion
    // -----------------------------------------------------------------------

    #[test]
    fn flash_pair_rejected_when_repay_before_borrow() {
        let user = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let transfers = vec![
            Transfer { transfer_id: 1, from: user, to: lender, asset: token, amount: U256::from(1_001u64), execution_index: 2, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
            Transfer { transfer_id: 2, from: lender, to: user, asset: token, amount: U256::from(1_000u64), execution_index: 5, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
        ];
        let flow = make_flow(vec![
            ((lender, token), FlowEntry { gross_in: U256::from(1_001u64), gross_out: U256::from(1_000u64), net: I256::from_raw(U256::from(1u64)) }),
        ]);
        let result = has_lender_paired_flash_transfer(&transfers, user, &flow);
        assert!(!result, "repay before borrow should not match flash loan");
    }

    #[test]
    fn flash_pair_rejected_for_router() {
        let user = addr(1);
        let router = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let transfers = vec![
            Transfer { transfer_id: 1, from: router, to: user, asset: token, amount: U256::from(1_000u64), execution_index: 0, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
            Transfer { transfer_id: 2, from: user, to: router, asset: token, amount: U256::from(1_000u64), execution_index: 1, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
        ];
        let flow = make_flow(vec![
            ((router, token), FlowEntry { gross_in: U256::from(1_000u64), gross_out: U256::from(1_000u64), net: I256::ZERO }),
        ]);
        let result = has_lender_paired_flash_transfer(&transfers, user, &flow);
        assert!(!result, "net-zero router should not match flash loan");
    }

    #[test]
    fn flash_pair_accepted_for_non_router_with_ordering() {
        let user = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));
        let transfers = vec![
            Transfer { transfer_id: 1, from: lender, to: user, asset: token, amount: U256::from(1_000u64), execution_index: 0, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
            Transfer { transfer_id: 2, from: user, to: lender, asset: token, amount: U256::from(1_001u64), execution_index: 5, call_depth: 0, log_index: None, trace_raw_index: None, movement_source: MovementSource::Trace, host_trace_depth: 0, execution_caller: alloy_primitives::Address::ZERO, origin_trace: vec![], origin_uncertain: false },
        ];
        let flow = make_flow(vec![
            ((lender, token), FlowEntry { gross_in: U256::from(1_001u64), gross_out: U256::from(1_000u64), net: I256::from_raw(U256::from(1u64)) }),
        ]);
        let result = has_lender_paired_flash_transfer(&transfers, user, &flow);
        assert!(result, "non-router lender with correct ordering should match");
    }

    #[test]
    fn delegated_multi_venue_route_detected() {
        let signer = addr(1);
        let actor = addr(2);
        let pool1 = addr(3);
        let pool2 = addr(4);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let wbtc = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            (
                (signer, eth),
                FlowEntry {
                    gross_in: U256::from(110u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(110u64)),
                },
            ),
            (
                (actor, eth),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (actor, usdc),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::from(200u64),
                    net: I256::ZERO,
                },
            ),
            (
                (actor, wbtc),
                FlowEntry {
                    gross_in: U256::from(120u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(120u64)),
                },
            ),
            (
                (pool1, eth),
                FlowEntry {
                    gross_in: U256::from(100u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (pool1, usdc),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(200u64),
                    net: -I256::from_raw(U256::from(200u64)),
                },
            ),
            (
                (pool2, usdc),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(200u64)),
                },
            ),
            (
                (pool2, wbtc),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(120u64),
                    net: -I256::from_raw(U256::from(120u64)),
                },
            ),
        ]);
        let prims = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![pool1],
                vec![eth, usdc],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![pool2],
                vec![usdc, wbtc],
                vec![],
            ),
        ];
        let ctx = ScoringContext::new(
            &flow,
            &prims,
            &[],
            signer,
            actor,
            crate::stratergy_topology::StructuralRegime::ExchangeOnly,
        );
        assert!(delegated_multi_venue_route(&ctx));
    }

    #[test]
    fn delegated_multi_venue_route_false_when_initiator_in_exchange_primitive() {
        let signer = addr(1);
        let actor = addr(2);
        let pool1 = addr(3);
        let pool2 = addr(4);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            (
                (actor, eth),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (actor, usdc),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(200u64)),
                },
            ),
            (
                (pool1, eth),
                FlowEntry {
                    gross_in: U256::from(100u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (pool1, usdc),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(200u64),
                    net: -I256::from_raw(U256::from(200u64)),
                },
            ),
            (
                (pool2, usdc),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(200u64)),
                },
            ),
            (
                (pool2, eth),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(190u64),
                    net: -I256::from_raw(U256::from(190u64)),
                },
            ),
        ]);
        let prims = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![signer, pool1],
                vec![eth, usdc],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![pool2],
                vec![usdc, eth],
                vec![],
            ),
        ];
        let ctx = ScoringContext::new(
            &flow,
            &prims,
            &[],
            signer,
            actor,
            crate::stratergy_topology::StructuralRegime::ExchangeOnly,
        );
        assert!(!delegated_multi_venue_route(&ctx));
    }
}
