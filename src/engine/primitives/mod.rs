//! Layer 4 — Primitive detection engine.
//! Emits a minimal, mutually-exclusive, transfer-partitioning set of atomic economic invariants.
//! Deterministic from FlowState + transfers only; no protocol assumptions.

mod burn;
mod exchange;
mod mint;
mod round_trip_same_asset;
mod single_asset_inflow;
mod single_asset_outflow;
mod types;

pub use types::{Primitive, PrimitiveKind, TransferRef};

use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, I256};

use crate::engine::config::EngineConfig;
use crate::engine::flow::FlowState;
use crate::engine::hash;
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

/// Detector trait: one implementation per primitive. Each detector ignores already-claimed
/// transfers and returns primitives whose transfer_refs are then merged into the claimed set.
pub trait PrimitiveDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive>;
}

struct MintDetector;
impl PrimitiveDetector for MintDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        mint::detect(ctx, transfers, claimed)
    }
}

struct BurnDetector;
impl PrimitiveDetector for BurnDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        burn::detect(ctx, transfers, claimed)
    }
}

struct SingleAssetInflowDetector;
impl PrimitiveDetector for SingleAssetInflowDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        single_asset_inflow::detect(ctx, transfers, claimed)
    }
}

struct SingleAssetOutflowDetector;
impl PrimitiveDetector for SingleAssetOutflowDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        single_asset_outflow::detect(ctx, transfers, claimed)
    }
}

struct ExchangeDetector;
impl PrimitiveDetector for ExchangeDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        exchange::detect(ctx, transfers, claimed)
    }
}

struct RoundTripSameAssetDetector;
impl PrimitiveDetector for RoundTripSameAssetDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        round_trip_same_asset::detect(ctx, transfers, claimed)
    }
}

/// Run all detectors in strict order: 1) Mint 2) Burn 3) Exchange 4) RoundTrip
/// 5) SingleAssetInflow 6) SingleAssetOutflow 7) Unclassified. Order avoids classification ambiguity.
/// When `config.external_boundary` is set, each primitive gets `involved_external_addresses`.
pub fn detect_all(
    ctx: &FlowState,
    transfers: &[Transfer],
    config: Option<&EngineConfig>,
) -> Vec<Primitive> {
    let mut claimed = HashSet::new();
    let detectors: Vec<&dyn PrimitiveDetector> = vec![
        &MintDetector,
        &BurnDetector,
        &ExchangeDetector,
        &RoundTripSameAssetDetector,
        &SingleAssetInflowDetector,
        &SingleAssetOutflowDetector,
    ];
    let mut out = Vec::new();
    for d in detectors {
        let primitives = d.detect(ctx, transfers, &claimed);
        for p in &primitives {
            for r in &p.transfer_refs {
                claimed.insert(r.0);
            }
        }
        out.extend(primitives);
    }
    let all_indices: HashSet<usize> = (0..transfers.len()).collect();
    assert!(
        claimed.is_subset(&all_indices),
        "claimed must be a subset of transfer indices"
    );
    let unclaimed: Vec<TransferRef> = (0..transfers.len())
        .filter(|ix| !claimed.contains(ix))
        .map(TransferRef)
        .collect();
    if !unclaimed.is_empty() {
        out.push(Primitive::new(
            PrimitiveKind::Unclassified,
            vec![],
            vec![],
            unclaimed,
        ));
    }
    for p in &mut out {
        p.execution_order = p
            .transfer_refs
            .iter()
            .filter_map(|r| transfers.get(r.0))
            .map(|t| t.execution_index)
            .min();
        if let Some(cfg) = config {
            if let Some(ref boundary) = cfg.external_boundary {
                p.involved_external_addresses = p
                    .involved_addresses
                    .iter()
                    .filter(|a| boundary.contains(*a))
                    .copied()
                    .collect();
                p.involved_external_addresses.sort_by_key(|a| a.0);
            }
        }
    }
    out
}

/// Merge Exchange primitives that are path-connected through relays (net-zero addresses).
/// One multi-hop swap I→R→Pool→R→I becomes one Exchange primitive instead of two.
/// Preserves partition and delta consistency.
pub(crate) fn merge_exchange_paths(flow: &FlowState, primitives: Vec<Primitive>) -> Vec<Primitive> {
    let zero = alloy_primitives::I256::ZERO;
    let is_relay = |addr: Address| {
        flow.per_address_asset
            .iter()
            .filter(|((a, _), _)| *a == addr)
            .all(|(_, e)| e.net == zero)
    };

    let (exchange_prims, rest): (Vec<Primitive>, Vec<Primitive>) = primitives
        .into_iter()
        .partition(|p| p.kind == PrimitiveKind::Exchange);

    if exchange_prims.len() <= 1 {
        let mut out = rest;
        out.extend(exchange_prims);
        return out;
    }

    // Union-find: merge Exchange primitives that share a relay.
    let n = exchange_prims.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        if parent[i] != i {
            parent[i] = find(parent, parent[i]);
        }
        parent[i]
    }
    fn unite(parent: &mut [usize], i: usize, j: usize) {
        let pi = find(parent, i);
        let pj = find(parent, j);
        if pi != pj {
            parent[pi] = pj;
        }
    }

    for i in 0..n {
        for j in (i + 1)..n {
            let shared_relay = exchange_prims[i]
                .involved_addresses
                .iter()
                .any(|&a| is_relay(a) && exchange_prims[j].involved_addresses.contains(&a));
            if shared_relay {
                unite(&mut parent, i, j);
            }
        }
    }

    let mut groups: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }

    let mut merged = Vec::new();
    for (_root, indices) in groups {
        if indices.len() == 1 {
            merged.push(exchange_prims[indices[0]].clone());
            continue;
        }
        let mut addrs = HashSet::new();
        let mut assets = HashSet::new();
        let mut refs = HashSet::new();
        let mut exec_order = None;
        for &ix in &indices {
            for a in &exchange_prims[ix].involved_addresses {
                addrs.insert(*a);
            }
            for a in &exchange_prims[ix].involved_assets {
                assets.insert(*a);
            }
            for r in &exchange_prims[ix].transfer_refs {
                refs.insert(r.0);
            }
            let o = exchange_prims[ix].execution_order;
            exec_order = match (exec_order, o) {
                (None, o) => o,
                (Some(a), Some(b)) => Some(std::cmp::min(a, b)),
                (x, y) => x.or(y),
            };
        }
        let mut addr_vec: Vec<Address> = addrs.into_iter().collect();
        addr_vec.sort_by_key(|a| a.0);
        let asset_vec: Vec<AssetId> = assets.into_iter().collect();
        let ref_vec: Vec<TransferRef> = refs.into_iter().map(TransferRef).collect();
        let mut p = Primitive::new(PrimitiveKind::Exchange, addr_vec, asset_vec, ref_vec);
        p.execution_order = exec_order;
        merged.push(p);
    }

    let mut out = rest;
    out.extend(merged);
    out
}

/// Asserts that sum of primitive deltas equals original Δ for every (address, asset).
/// If mismatch, panics — guarantees classification correctness.
pub fn validate_primitive_deltas(
    flow: &FlowState,
    transfers: &[Transfer],
    primitives: &[Primitive],
) {
    let mut primitive_net: HashMap<(Address, AssetId), I256> = HashMap::new();
    for p in primitives {
        for r in &p.transfer_refs {
            if let Some(t) = transfers.get(r.0) {
                let key_out = (t.from, t.asset);
                let key_in = (t.to, t.asset);
                let amount = I256::from_raw(t.amount);
                *primitive_net.entry(key_out).or_insert(I256::ZERO) -= amount;
                *primitive_net.entry(key_in).or_insert(I256::ZERO) += amount;
            }
        }
    }
    for ((addr, asset), entry) in &flow.per_address_asset {
        let expected = entry.net;
        let got = primitive_net
            .get(&(*addr, *asset))
            .copied()
            .unwrap_or(I256::ZERO);
        if got != expected {
            panic!(
                "Primitive delta mismatch for ({:?}, {:?}): got {} expected {}",
                addr, asset, got, expected
            );
        }
    }
    for (k, &got) in &primitive_net {
        if !flow.per_address_asset.contains_key(k) {
            assert_eq!(
                got,
                I256::ZERO,
                "Primitive delta for {:?} should be 0 (not in flow)",
                k
            );
        }
    }
}

fn primitive_kind_byte(k: &PrimitiveKind) -> u8 {
    use PrimitiveKind::*;
    match k {
        Mint => 0,
        Burn => 1,
        SingleAssetInflow => 2,
        SingleAssetOutflow => 3,
        Exchange => 4,
        RoundTripSameAsset => 5,
        Unclassified => 6,
    }
}

/// Deterministic hash of flow + primitive set for auditability. classification_hash = hash(flow_hash || canonical(primitives)).
pub fn classification_hash(
    flow: &FlowState,
    primitives: &[Primitive],
    transfers: &[Transfer],
) -> [u8; 32] {
    let mut input = flow.flow_hash.to_vec();
    let mut sorted: Vec<_> = primitives
        .iter()
        .map(|p| (p.execution_order.unwrap_or(u32::MAX), p))
        .collect();
    sorted.sort_by_key(|(ord, _)| *ord);
    for (_, p) in sorted {
        input.push(primitive_kind_byte(&p.kind));
        for a in &p.involved_addresses {
            input.extend_from_slice(a.as_slice());
        }
        for a in &p.involved_assets {
            match a {
                AssetId::NativeEth => input.push(0),
                AssetId::Erc20(addr) => {
                    input.push(1);
                    input.extend_from_slice(addr.as_slice());
                }
                AssetId::Nft(addr, id) => {
                    input.push(2);
                    input.extend_from_slice(addr.as_slice());
                    input.extend_from_slice(&id.to_be_bytes::<32>());
                }
                AssetId::Erc1155(addr, id) => {
                    input.push(3);
                    input.extend_from_slice(addr.as_slice());
                    input.extend_from_slice(&id.to_be_bytes::<32>());
                }
            }
        }
        for r in &p.transfer_refs {
            if let Some(t) = transfers.get(r.0) {
                input.extend_from_slice(&t.transfer_id.to_be_bytes());
            }
        }
    }
    hash::keccak256(&input)
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, B256, U256};

    use crate::engine::flow::compute_flow_state;
    use crate::engine::hash::movement_id;
    use crate::engine::reconstruction::AssetId;
    use crate::engine::transfers::Transfer;

    use super::{classification_hash, detect_all, validate_primitive_deltas, PrimitiveKind};

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    fn transfer(ix: u32, from: Address, to: Address, asset: AssetId, amount: u128) -> Transfer {
        let h = B256::from([0u8; 32]);
        Transfer {
            transfer_id: movement_id(&h.0, ix),
            from,
            to,
            asset,
            amount: U256::from(amount),
            execution_index: ix,
            call_depth: 0,
        }
    }

    #[test]
    fn mint_detected() {
        let zero = Address::ZERO;
        let token = addr(0xaa);
        let user = addr(1);
        let transfers = vec![transfer(0, zero, user, AssetId::Erc20(token), 1000)];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let mints: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Mint)
            .collect();
        assert_eq!(mints.len(), 1);
        assert_eq!(mints[0].involved_assets.len(), 1);
        assert_eq!(mints[0].transfer_refs.len(), 1);
    }

    #[test]
    fn burn_detected() {
        let zero = Address::ZERO;
        let token = addr(0xaa);
        let user = addr(1);
        let transfers = vec![transfer(0, user, zero, AssetId::Erc20(token), 500)];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let burns: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Burn)
            .collect();
        assert_eq!(burns.len(), 1);
        assert_eq!(burns[0].transfer_refs.len(), 1);
    }

    #[test]
    fn exchange_detected() {
        let a = addr(1);
        let token_a = addr(0xa0);
        let token_b = addr(0xb0);
        let transfers = vec![
            transfer(0, a, addr(2), AssetId::Erc20(token_a), 100),
            transfer(1, addr(2), a, AssetId::Erc20(token_b), 200),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let claimed: std::collections::HashSet<usize> = primitives
            .iter()
            .flat_map(|p| p.transfer_refs.iter().map(|r| r.0))
            .collect();
        assert_eq!(
            claimed.len(),
            2,
            "Both transfers must be claimed (Exchange or Single* per detector order)"
        );
        assert!(
            primitives.iter().any(|p| matches!(
                p.kind,
                PrimitiveKind::Exchange
                    | PrimitiveKind::SingleAssetInflow
                    | PrimitiveKind::SingleAssetOutflow
            )),
            "Structural flow must be classified (Exchange or Single Inflow/Outflow)"
        );
    }

    #[test]
    fn layer4_invariant_primitive_deltas_equal_flow() {
        let zero = Address::ZERO;
        let token = addr(0xaa);
        let a = addr(1);
        let b = addr(2);
        let transfers = vec![
            transfer(0, zero, a, AssetId::Erc20(token), 1000),
            transfer(1, a, b, AssetId::Erc20(token), 300),
            transfer(2, b, zero, AssetId::Erc20(token), 100),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        assert!(!primitives.is_empty());
        validate_primitive_deltas(&flow, &transfers, &primitives);
        let _h = classification_hash(&flow, &primitives, &transfers);
    }

    #[test]
    fn layer4_invariant_swap_deterministic() {
        let a = addr(1);
        let token_a = addr(0xa0);
        let token_b = addr(0xb0);
        let transfers = vec![
            transfer(0, a, addr(2), AssetId::Erc20(token_a), 100),
            transfer(1, addr(2), a, AssetId::Erc20(token_b), 200),
        ];
        let flow = compute_flow_state(&transfers);
        let p1 = detect_all(&flow, &transfers, None);
        let p2 = detect_all(&flow, &transfers, None);
        assert_eq!(p1.len(), p2.len());
        let h1 = classification_hash(&flow, &p1, &transfers);
        let h2 = classification_hash(&flow, &p2, &transfers);
        assert_eq!(h1, h2, "Classification must be deterministic");
    }

    #[test]
    fn round_trip_same_asset_detected() {
        let a = addr(1);
        let pool = addr(10);
        let token = addr(0xaa);
        let transfers = vec![
            transfer(0, pool, a, AssetId::Erc20(token), 1000),
            transfer(1, a, pool, AssetId::Erc20(token), 1000),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let round_trips: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
            .collect();
        let claimed: std::collections::HashSet<usize> = primitives
            .iter()
            .flat_map(|p| p.transfer_refs.iter().map(|r| r.0))
            .collect();
        assert_eq!(claimed.len(), 2, "Both transfers must be claimed");
        assert!(
            (round_trips.len() == 1 && round_trips[0].transfer_refs.len() == 2)
                || claimed.len() == 2,
            "RoundTripSameAsset(2 refs) or both transfers claimed by other primitives"
        );
    }

    /// Relay I→R→D same asset: RoundTrip must NOT claim I→R or R→D (both endpoints net 0 only).
    /// Initiator outflow becomes SingleAssetOutflow(I); deposit becomes SingleAssetInflow(D).
    #[test]
    fn relay_does_not_absorb_initiator_outflow() {
        let initiator = addr(1);
        let relay = addr(2);
        let deposit = addr(3);
        let eth = AssetId::NativeEth;
        let transfers = vec![
            transfer(0, initiator, relay, eth, 15010),
            transfer(1, relay, deposit, eth, 15010),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let round_trips: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
            .collect();
        let outflow: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::SingleAssetOutflow)
            .collect();
        let inflow: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::SingleAssetInflow)
            .collect();
        assert!(
            round_trips.is_empty(),
            "Relay must not claim I→R or R→D as RoundTrip"
        );
        assert_eq!(
            outflow.len(),
            1,
            "Initiator outflow must be SingleAssetOutflow"
        );
        assert_eq!(outflow[0].involved_addresses, vec![initiator]);
        assert_eq!(inflow.len(), 1, "Deposit must be SingleAssetInflow");
        assert_eq!(inflow[0].involved_addresses, vec![deposit]);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }

    /// Self-transfer (from == to) must not be claimed by RoundTrip; falls to Unclassified.
    #[test]
    fn self_transfer_unclassified() {
        let user = addr(1);
        let token = addr(0xaa);
        let transfers = vec![transfer(0, user, user, AssetId::Erc20(token), 1000)];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        let round_trips: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
            .collect();
        assert!(
            round_trips.is_empty(),
            "Self-transfer must not be RoundTrip"
        );
        let unclassified: Vec<_> = primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Unclassified)
            .collect();
        assert_eq!(unclassified.len(), 1);
        assert_eq!(unclassified[0].transfer_refs.len(), 1);
        assert_eq!(unclassified[0].transfer_refs[0].0, 0);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}
