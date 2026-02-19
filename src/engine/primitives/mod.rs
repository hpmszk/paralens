//! Layer 4 — Primitive detection engine.
//! Detects atomic economic behaviors from FlowState and transfers.

mod collateral_seizure;
mod exchange;
mod liquidity_add;
mod liquidity_remove;
mod loop_detector;
mod burn;
mod mint;
mod repayment;
mod temporary_borrow;
mod types;

pub use types::{Primitive, PrimitiveKind, TransferRef};

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;

/// Detector trait: one implementation per primitive (or group).
pub trait PrimitiveDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive>;
}

struct MintDetector;
impl PrimitiveDetector for MintDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        mint::detect(ctx, transfers)
    }
}

struct BurnDetector;
impl PrimitiveDetector for BurnDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        burn::detect(ctx, transfers)
    }
}

struct ExchangeDetector;
impl PrimitiveDetector for ExchangeDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        exchange::detect(ctx, transfers)
    }
}

struct TemporaryBorrowDetector;
impl PrimitiveDetector for TemporaryBorrowDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        temporary_borrow::detect(ctx, transfers)
    }
}

struct RepaymentDetector;
impl PrimitiveDetector for RepaymentDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        repayment::detect(ctx, transfers)
    }
}

struct LiquidityAddDetector;
impl PrimitiveDetector for LiquidityAddDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        liquidity_add::detect(ctx, transfers)
    }
}

struct LiquidityRemoveDetector;
impl PrimitiveDetector for LiquidityRemoveDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        liquidity_remove::detect(ctx, transfers)
    }
}

struct LoopDetector;
impl PrimitiveDetector for LoopDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        loop_detector::detect(ctx, transfers)
    }
}

struct CollateralSeizureDetector;
impl PrimitiveDetector for CollateralSeizureDetector {
    fn detect(&self, ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
        collateral_seizure::detect(ctx, transfers)
    }
}

/// Run all registered detectors and return combined primitives.
pub fn detect_all(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let detectors: Vec<&dyn PrimitiveDetector> = vec![
        &MintDetector,
        &BurnDetector,
        &ExchangeDetector,
        &TemporaryBorrowDetector,
        &RepaymentDetector,
        &LiquidityAddDetector,
        &LiquidityRemoveDetector,
        &LoopDetector,
        &CollateralSeizureDetector,
    ];
    let mut out = Vec::new();
    for d in detectors {
        out.extend(d.detect(ctx, transfers));
    }
    out
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, B256, U256};

    use crate::engine::flow::compute_flow_state;
    use crate::engine::reconstruction::AssetId;
    use crate::engine::transfers::Transfer;
    use crate::engine::hash::movement_id;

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
        let transfers = vec![
            transfer(0, zero, user, AssetId::Erc20(token), 1000),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers);
        let mints: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::Mint).collect();
        assert_eq!(mints.len(), 1);
        assert_eq!(mints[0].involved_assets.len(), 1);
        assert_eq!(mints[0].transfer_refs.len(), 1);
    }

    #[test]
    fn burn_detected() {
        let zero = Address::ZERO;
        let token = addr(0xaa);
        let user = addr(1);
        let transfers = vec![
            transfer(0, user, zero, AssetId::Erc20(token), 500),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers);
        let burns: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::Burn).collect();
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
        let primitives = detect_all(&flow, &transfers);
        let exchanges: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::Exchange).collect();
        assert!(!exchanges.is_empty());
    }

    #[test]
    fn temporary_borrow_or_repayment_detected() {
        let a = addr(1);
        let pool = addr(10);
        let token = addr(0xaa);
        let transfers = vec![
            transfer(0, pool, a, AssetId::Erc20(token), 1000),
            transfer(1, a, pool, AssetId::Erc20(token), 1000),
        ];
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers);
        let borrows: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::TemporaryBorrow).collect();
        let repayments: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::Repayment).collect();
        let loops: Vec<_> = primitives.iter().filter(|p| p.kind == PrimitiveKind::Loop).collect();
        assert!(borrows.len() >= 1 || repayments.len() >= 1 || loops.len() >= 1);
    }
}
