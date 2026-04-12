//! Per-address economic roles derived from flow + primitives (+ optional USD hints).
//! Canonical actor resolution: [`TransactionRoles`] via [`AddressRoleClassifier::resolve`].

use std::collections::{HashMap, HashSet};

use ahash::AHashMap;
use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind};
use crate::semantic::signals::{infer_profit_actor_address, route_forms_cycle_from, PriceHintContext};

/// Minimum USD surplus to treat an address as a profit taker when prices are available.
pub const PROFIT_DUST_THRESHOLD_USD: f64 = 5.0;

/// Max |net_usd| for an address to still be considered an executor/router (dust).
const EXECUTOR_NET_USD_DUST: f64 = 25.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EconomicRole {
    FundingActor,
    Executor,
    LiquidityPool,
    ProtocolFee,
    ProfitActor,
    Relay,
    BlockProposer,
    Ambiguous,
}

/// Single source of truth for economic actors after role classification (Layer 6).
#[derive(Clone, Debug)]
pub struct TransactionRoles {
    pub roles: HashMap<Address, EconomicRole>,
    /// Address whose net deltas define scoring, PnL balance space, and primary economic context.
    pub scoring_actor: Address,
    /// Extractable surplus holder on a cyclic route (if any).
    pub profit_actor: Option<Address>,
    pub funding_actor: Option<Address>,
    pub executor: Option<Address>,
    pub fee_sinks: Vec<Address>,
    /// Confidence in [`Self::scoring_actor`] attribution \[0, 1\].
    pub actor_confidence: f64,
}

impl TransactionRoles {
    /// Minimal placeholder for tests and legacy call sites before full classification.
    pub fn fallback(signer: Address) -> Self {
        let mut roles = HashMap::new();
        roles.insert(signer, EconomicRole::Ambiguous);
        Self {
            roles,
            scoring_actor: signer,
            profit_actor: None,
            funding_actor: None,
            executor: None,
            fee_sinks: vec![],
            actor_confidence: 0.5,
        }
    }
}

pub struct AddressRoleClassifier<'a> {
    pub flow: &'a FlowState,
    pub primitives: &'a [Primitive],
    pub prices: &'a PriceHintContext,
    /// `tx.from` — identity only; used for [`EconomicRole::FundingActor`] and signer heuristics.
    pub signer: Address,
    /// Pool-edge / cycle anchor (typically effective initiator after gas-only EOA promotion).
    pub cycle_anchor: Address,
    pub block_miner: Option<Address>,
}

impl<'a> AddressRoleClassifier<'a> {
    pub fn classify_all(&self) -> HashMap<Address, EconomicRole> {
        let mut roles = HashMap::new();
        for addr in self.addresses_in_flow() {
            roles.insert(addr, self.classify_address(addr));
        }
        roles
    }

    /// Full resolution: roles map + deterministic `scoring_actor` / `profit_actor` / fee sinks.
    pub fn resolve(&self, user_boundary: Address, user_boundary_swap_shape: bool) -> TransactionRoles {
        let roles = self.classify_all();
        let route_cycle =
            route_forms_cycle_from(self.flow, self.primitives, self.cycle_anchor);

        let mut fee_sinks: Vec<Address> = roles
            .iter()
            .filter(|(_, r)| **r == EconomicRole::ProtocolFee)
            .map(|(a, _)| *a)
            .collect();
        fee_sinks.sort_by_key(|a| a.0);

        let mut profit_candidates: Vec<Address> = roles
            .iter()
            .filter(|(_, r)| **r == EconomicRole::ProfitActor)
            .map(|(a, _)| *a)
            .collect();
        profit_candidates.sort_by_key(|a| a.0);

        let mut profit_actor = if route_cycle && profit_candidates.len() == 1 {
            Some(profit_candidates[0])
        } else if route_cycle && profit_candidates.len() > 1 {
            profit_candidates
                .iter()
                .max_by(|x, y| {
                    self.net_usd(**x)
                        .partial_cmp(&self.net_usd(**y))
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| y.cmp(x))
                })
                .copied()
                .or_else(|| profit_candidates.first().copied())
        } else {
            None
        };

        if profit_actor.is_none() && route_cycle {
            profit_actor = infer_profit_actor_address(self.flow, self.primitives, self.cycle_anchor);
        }

        let funding_actor = if matches!(roles.get(&self.signer), Some(EconomicRole::FundingActor)) {
            Some(self.signer)
        } else {
            roles
                .iter()
                .filter(|(_, r)| **r == EconomicRole::FundingActor)
                .map(|(a, _)| *a)
                .min()
        };

        let executor = roles
            .iter()
            .filter(|(_, r)| **r == EconomicRole::Executor)
            .map(|(a, _)| *a)
            .min_by_key(|a| a.0);

        let scoring_actor = self.resolve_scoring_actor(
            &roles,
            user_boundary,
            user_boundary_swap_shape,
            route_cycle,
            profit_actor,
            executor,
        );

        let actor_confidence = if profit_actor == Some(scoring_actor) && route_cycle {
            0.9
        } else if user_boundary == scoring_actor && !user_boundary.is_zero() && user_boundary_swap_shape {
            0.8
        } else if scoring_actor == self.signer {
            0.75
        } else {
            0.55
        };

        TransactionRoles {
            roles,
            scoring_actor,
            profit_actor,
            funding_actor,
            executor,
            fee_sinks,
            actor_confidence,
        }
    }

    fn resolve_scoring_actor(
        &self,
        roles: &HashMap<Address, EconomicRole>,
        user_boundary: Address,
        user_boundary_swap_shape: bool,
        route_cycle: bool,
        profit_actor: Option<Address>,
        executor: Option<Address>,
    ) -> Address {
        if route_cycle {
            if let Some(pa) = profit_actor {
                if !matches!(
                    roles.get(&pa),
                    Some(EconomicRole::LiquidityPool | EconomicRole::ProtocolFee)
                ) {
                    return pa;
                }
            }
        }

        if !user_boundary.is_zero()
            && user_boundary_swap_shape
            && !matches!(
                roles.get(&user_boundary),
                Some(
                    EconomicRole::LiquidityPool
                        | EconomicRole::ProtocolFee
                        | EconomicRole::BlockProposer
                )
            )
        {
            return user_boundary;
        }

        if self.signer_meaningful_outflow() {
            return self.signer;
        }

        if let Some(ex) = executor {
            if !ex.is_zero() {
                return ex;
            }
        }

        if let Some(c) = find_conductor(self.flow) {
            return c;
        }
        if let Some(fa) = flow_actor(self.flow, self.primitives) {
            return fa;
        }
        if !user_boundary.is_zero() {
            return user_boundary;
        }
        self.signer
    }

    fn signer_meaningful_outflow(&self) -> bool {
        self.flow.per_address_asset.iter().any(|((a, asset), e)| {
            *a == self.signer
                && ((e.gross_out > U256::ZERO && *asset != AssetId::NativeEth) || e.gross_in > U256::ZERO)
        })
    }

    pub fn profit_actor_address(&self) -> Option<Address> {
        self.resolve(Address::ZERO, false).profit_actor
    }

    fn addresses_in_flow(&self) -> HashSet<Address> {
        self.flow
            .per_address_asset
            .keys()
            .map(|(a, _)| *a)
            .collect()
    }

    fn classify_address(&self, addr: Address) -> EconomicRole {
        if self.is_block_proposer(addr) {
            return EconomicRole::BlockProposer;
        }
        if self.is_liquidity_pool(addr) {
            return EconomicRole::LiquidityPool;
        }
        if self.only_native_eth_funding(addr) && !self.participates_in_any_swap(addr) {
            return EconomicRole::FundingActor;
        }
        if self.looks_like_protocol_fee(addr) {
            return EconomicRole::ProtocolFee;
        }
        if self.is_bidirectional_multi_asset(addr) && self.net_usd_dust(addr) {
            return EconomicRole::Executor;
        }
        if self.is_pure_relay(addr) {
            return EconomicRole::Relay;
        }
        if route_forms_cycle_from(self.flow, self.primitives, self.cycle_anchor)
            && self.net_usd(addr) > PROFIT_DUST_THRESHOLD_USD
        {
            return EconomicRole::ProfitActor;
        }
        EconomicRole::Ambiguous
    }

    fn is_block_proposer(&self, addr: Address) -> bool {
        self.block_miner == Some(addr)
    }

    fn exchange_involvement_count(&self, addr: Address) -> usize {
        self.primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&addr))
            .count()
    }

    fn one_leg_pool_book(&self, addr: Address) -> bool {
        for p in self.primitives {
            if p.kind != PrimitiveKind::Exchange || !p.involved_addresses.contains(&addr) {
                continue;
            }
            let mut has_pos = false;
            let mut has_neg = false;
            for asset in &p.involved_assets {
                if let Some(entry) = self.flow.per_address_asset.get(&(addr, *asset)) {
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

    fn is_liquidity_pool(&self, addr: Address) -> bool {
        self.exchange_involvement_count(addr) == 1 && self.one_leg_pool_book(addr)
    }

    pub(crate) fn participates_in_any_swap(&self, addr: Address) -> bool {
        self.primitives.iter().any(|p| {
            p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&addr)
        })
    }

    fn only_native_eth_funding(&self, addr: Address) -> bool {
        let mut any_eth_out = false;
        for ((a, asset), e) in &self.flow.per_address_asset {
            if *a != addr {
                continue;
            }
            match asset {
                AssetId::NativeEth => {
                    if e.gross_out > U256::ZERO {
                        any_eth_out = true;
                    }
                }
                _ => {
                    if e.gross_in > U256::ZERO || e.gross_out > U256::ZERO {
                        return false;
                    }
                }
            }
        }
        any_eth_out
    }

    fn looks_like_protocol_fee(&self, addr: Address) -> bool {
        if self.participates_in_any_swap(addr) {
            return false;
        }
        if !self
            .flow
            .per_address_asset
            .iter()
            .all(|((a, _), e)| *a != addr || e.gross_out == U256::ZERO)
        {
            return false;
        }
        let mut total_in = U256::ZERO;
        for ((a, _), e) in &self.flow.per_address_asset {
            if *a == addr {
                total_in = total_in.saturating_add(e.gross_in);
            }
        }
        if total_in == U256::ZERO {
            return false;
        }
        self.inflow_is_fee_proportional(addr, total_in)
    }

    /// Gross volume on Exchange primitives whose assets overlap this address's inflows (fee sinks are not hubs).
    fn related_swap_volume_for_fee(&self, addr: Address) -> U256 {
        let addr_inflow_assets: HashSet<AssetId> = self
            .flow
            .per_address_asset
            .iter()
            .filter(|((a, _), e)| *a == addr && e.gross_in > U256::ZERO)
            .map(|((_, asset), _)| *asset)
            .collect();
        if addr_inflow_assets.is_empty() {
            return U256::ZERO;
        }

        let mut vol = U256::ZERO;
        for p in self.primitives {
            if p.kind != PrimitiveKind::Exchange {
                continue;
            }
            let overlaps = p
                .involved_assets
                .iter()
                .any(|a| addr_inflow_assets.contains(a));
            if !overlaps {
                continue;
            }
            for hub in &p.involved_addresses {
                for asset in &p.involved_assets {
                    if let Some(e) = self.flow.per_address_asset.get(&(*hub, *asset)) {
                        vol = vol.saturating_add(e.gross_in.saturating_add(e.gross_out));
                    }
                }
            }
        }
        vol
    }

    fn inflow_is_fee_proportional(&self, addr: Address, gross_in: U256) -> bool {
        let related_volume = self.related_swap_volume_for_fee(addr);
        if related_volume == U256::ZERO {
            return false;
        }
        gross_in.saturating_mul(U256::from(10_000u64)) > related_volume
            && gross_in.saturating_mul(U256::from(50u64)) < related_volume
    }

    fn distinct_assets_touched(&self, addr: Address) -> usize {
        self.flow
            .per_address_asset
            .keys()
            .filter(|(a, _)| *a == addr)
            .map(|(_, asset)| asset)
            .collect::<HashSet<_>>()
            .len()
    }

    fn is_bidirectional_multi_asset(&self, addr: Address) -> bool {
        self.distinct_assets_touched(addr) >= 2 && {
            let mut pos = false;
            let mut neg = false;
            for ((a, _), e) in &self.flow.per_address_asset {
                if *a != addr {
                    continue;
                }
                if e.net > I256::ZERO {
                    pos = true;
                }
                if e.net < I256::ZERO {
                    neg = true;
                }
            }
            pos && neg
        }
    }

    fn net_usd(&self, addr: Address) -> f64 {
        let mut total = 0.0_f64;
        for ((a, asset), e) in &self.flow.per_address_asset {
            if *a != addr || e.net == I256::ZERO {
                continue;
            }
            let Some((price, decimals)) = self.prices.asset_prices.get(asset) else {
                continue;
            };
            total += i256_to_f64_decimals(e.net, *decimals) * price;
        }
        total
    }

    fn net_usd_dust(&self, addr: Address) -> bool {
        self.net_usd(addr).abs() <= EXECUTOR_NET_USD_DUST
    }

    fn is_pure_relay(&self, addr: Address) -> bool {
        self.flow
            .per_address_asset
            .iter()
            .all(|((a, _), e)| *a != addr || e.net == I256::ZERO)
    }
}

pub(crate) fn find_conductor(flow: &FlowState) -> Option<Address> {
    let mut scores: AHashMap<Address, (usize, U256)> = AHashMap::new();
    for ((addr, _), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO {
            continue;
        }
        let e = scores.entry(*addr).or_insert((0, U256::ZERO));
        if entry.gross_in > U256::ZERO && entry.gross_out > U256::ZERO {
            e.0 += 1;
        }
        e.1 += entry.gross_in + entry.gross_out;
    }
    let mut candidates: Vec<(Address, usize, U256)> = scores
        .into_iter()
        .filter(|(_, (bidir, _))| *bidir > 0)
        .map(|(addr, (bidir, gross))| (addr, bidir, gross))
        .collect();
    candidates.sort_by(|(a_addr, a_b, a_g), (b_addr, b_b, b_g)| {
        b_b.cmp(a_b)
            .then_with(|| b_g.cmp(a_g))
            .then_with(|| a_addr.cmp(b_addr))
    });
    candidates.first().copied().map(|(addr, _, _)| addr)
}

pub(crate) fn flow_actor(flow: &FlowState, primitives: &[Primitive]) -> Option<Address> {
    let exchange_addrs: HashSet<Address> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_addresses.iter().copied())
        .collect();
    let mut by_addr: AHashMap<Address, U256> = AHashMap::new();
    for ((addr, _asset), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO || exchange_addrs.contains(addr) {
            continue;
        }
        let abs = entry.net.unsigned_abs();
        *by_addr.entry(*addr).or_insert(U256::ZERO) += abs;
    }
    let mut rows: Vec<(Address, U256)> = by_addr.into_iter().collect();
    rows.sort_by(|(a_addr, a_s), (b_addr, b_s)| b_s.cmp(a_s).then_with(|| a_addr.cmp(b_addr)));
    rows.first().map(|(a, _)| *a)
}

fn i256_to_f64_decimals(v: I256, decimals: u8) -> f64 {
    let is_negative = v.is_negative();
    let abs = if is_negative { -v } else { v };
    let bytes = abs.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    let raw = (hi as f64) * 2.0_f64.powi(128) + (lo as f64);
    let scaled = raw / 10_f64.powi((decimals.min(36)) as i32);
    if is_negative {
        -scaled
    } else {
        scaled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{FlowEntry, FlowState};
    use alloy_primitives::Address;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    #[test]
    fn profit_actor_requires_cycle_and_usd_when_priced() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let ten_usdc = 10_000_000u64;
        let flow = FlowState {
            per_address_asset: vec![
                (
                    (user, eth),
                    FlowEntry {
                        gross_in: U256::from(100u64),
                        gross_out: U256::from(100u64),
                        net: I256::ZERO,
                    },
                ),
                (
                    (user, usdc),
                    FlowEntry {
                        gross_in: U256::from(ten_usdc),
                        gross_out: U256::ZERO,
                        net: I256::from_raw(U256::from(ten_usdc)),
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
                        gross_out: U256::from(100u64),
                        net: -I256::from_raw(U256::from(100u64)),
                    },
                ),
            ]
            .into_iter()
            .collect(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let empty = PriceHintContext::default();
        let c = AddressRoleClassifier {
            flow: &flow,
            primitives: &prims,
            prices: &empty,
            signer: user,
            cycle_anchor: user,
            block_miner: None,
        };
        assert_ne!(c.classify_address(user), EconomicRole::ProfitActor);

        let mut px = PriceHintContext::default();
        px.asset_prices.insert(usdc, (1.0, 6));
        let c2 = AddressRoleClassifier {
            flow: &flow,
            primitives: &prims,
            prices: &px,
            signer: user,
            cycle_anchor: user,
            block_miner: None,
        };
        assert_eq!(c2.classify_address(user), EconomicRole::ProfitActor);
    }

    #[test]
    fn protocol_fee_sink_detected_without_being_exchange_hub() {
        let user = addr(1);
        let pool = addr(2);
        let vault = addr(3);
        let usdc = AssetId::Erc20(addr(0xaa));
        // Pool swaps ~1M units; vault receives 3000 (~0.3%) only inflow
        let flow = FlowState {
            per_address_asset: vec![
                (
                    (user, usdc),
                    FlowEntry {
                        gross_in: U256::from(1_000_000u64),
                        gross_out: U256::from(1_003_000u64),
                        net: -I256::from_raw(U256::from(3_000u64)),
                    },
                ),
                (
                    (pool, usdc),
                    FlowEntry {
                        gross_in: U256::from(1_003_000u64),
                        gross_out: U256::from(1_000_000u64),
                        net: I256::from_raw(U256::from(3_000u64)),
                    },
                ),
                (
                    (vault, usdc),
                    FlowEntry {
                        gross_in: U256::from(3_000u64),
                        gross_out: U256::ZERO,
                        net: I256::from_raw(U256::from(3_000u64)),
                    },
                ),
            ]
            .into_iter()
            .collect(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let prims = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![pool],
            vec![usdc],
            vec![],
        )];
        let c = AddressRoleClassifier {
            flow: &flow,
            primitives: &prims,
            prices: &PriceHintContext::default(),
            signer: user,
            cycle_anchor: user,
            block_miner: None,
        };
        assert_eq!(c.classify_address(vault), EconomicRole::ProtocolFee);
    }
}
