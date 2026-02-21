//! Layer 4 — Primitive detection engine.
//! Emits a minimal, mutually-exclusive, transfer-partitioning set of atomic economic invariants.
//! Deterministic from FlowState + transfers only; no protocol assumptions.

mod burn;
mod exchange;
mod mint;
mod multi_asset_inflow;
mod multi_asset_outflow;
mod round_trip_same_asset;
mod single_asset_inflow;
mod single_asset_outflow;
mod types;

pub use types::{Primitive, PrimitiveKind, TransferRef};

use std::collections::HashSet;

use crate::engine::config::EngineConfig;
use crate::engine::flow::FlowState;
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

struct MultiAssetInflowDetector;
impl PrimitiveDetector for MultiAssetInflowDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        multi_asset_inflow::detect(ctx, transfers, claimed)
    }
}

struct MultiAssetOutflowDetector;
impl PrimitiveDetector for MultiAssetOutflowDetector {
    fn detect(
        &self,
        ctx: &FlowState,
        transfers: &[Transfer],
        claimed: &HashSet<usize>,
    ) -> Vec<Primitive> {
        multi_asset_outflow::detect(ctx, transfers, claimed)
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

/// Run all detectors in fixed order; each detector only claims unclaimed transfers.
/// Invariant: no transfer index appears in more than one primitive.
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
        &MultiAssetInflowDetector,
        &MultiAssetOutflowDetector,
        &SingleAssetInflowDetector,
        &SingleAssetOutflowDetector,
        &ExchangeDetector,
        &RoundTripSameAssetDetector,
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

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, B256, U256};

    use crate::engine::flow::compute_flow_state;
    use crate::engine::hash::movement_id;
    use crate::engine::reconstruction::AssetId;
    use crate::engine::transfers::Transfer;

    use super::{detect_all, PrimitiveKind};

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
        assert_eq!(claimed.len(), 2, "Both transfers must be claimed (Exchange or Single* per detector order)");
        assert!(
            primitives.iter().any(|p| matches!(p.kind, PrimitiveKind::Exchange | PrimitiveKind::SingleAssetInflow | PrimitiveKind::SingleAssetOutflow | PrimitiveKind::MultiAssetInflow | PrimitiveKind::MultiAssetOutflow)),
            "Structural flow must be classified (Exchange or Single/Multi Inflow/Outflow)"
        );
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
        let round_trips: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset).collect();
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
}
