//! Layer 5 — Outcome classification from flow deltas.
//! Transaction-level: global net per asset (across all addresses). Reflects conservation laws.
//! Normal swaps → Neutral; arbitrage residue → NetPositive; fee leakage → NetNegative; leftovers → Mixed.

use std::collections::HashMap;

use alloy_primitives::I256;

use crate::engine::{AssetId, FlowState};

use super::classification::OutcomeKind;

/// Classify outcome from deltas only. Pure and deterministic.
/// Aggregates per asset first (global net per asset); then classifies.
/// Ignores zero-total assets. Empty flow → Neutral.
pub fn detect_outcome(deltas: &FlowState) -> OutcomeKind {
    let mut asset_totals: HashMap<AssetId, I256> = HashMap::new();

    for ((_, asset), entry) in &deltas.per_address_asset {
        *asset_totals.entry(*asset).or_insert(I256::ZERO) += entry.net;
    }

    let mut has_positive = false;
    let mut has_negative = false;

    for total in asset_totals.values() {
        if *total > I256::ZERO {
            has_positive = true;
        } else if *total < I256::ZERO {
            has_negative = true;
        }
    }

    match (has_positive, has_negative) {
        (false, false) => OutcomeKind::Neutral,
        (true, false) => OutcomeKind::NetPositive,
        (false, true) => OutcomeKind::NetNegative,
        (true, true) => OutcomeKind::Mixed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AssetId, FlowEntry};
    use alloy_primitives::Address;
    use std::collections::HashMap;

    fn flow_from_nets(nets: &[(Address, AssetId, I256)]) -> FlowState {
        let per_address_asset: HashMap<_, _> = nets
            .iter()
            .map(|&(addr, asset, net)| {
                let e = FlowEntry {
                    gross_in: Default::default(),
                    gross_out: Default::default(),
                    net,
                };
                ((addr, asset), e)
            })
            .collect();
        FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: Vec::new(),
        }
    }

    #[test]
    fn neutral_all_zero() {
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(a, AssetId::NativeEth, I256::ZERO)]);
        assert_eq!(detect_outcome(&flow), OutcomeKind::Neutral);
    }

    #[test]
    fn neutral_empty() {
        let flow = FlowState {
            per_address_asset: HashMap::new(),
            flow_hash: [0u8; 32],
            conservation_warnings: Vec::new(),
        };
        assert_eq!(detect_outcome(&flow), OutcomeKind::Neutral);
    }

    #[test]
    fn net_positive() {
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(
            a,
            AssetId::NativeEth,
            I256::from_raw(alloy_primitives::U256::from(100)),
        )]);
        assert_eq!(detect_outcome(&flow), OutcomeKind::NetPositive);
    }

    #[test]
    fn net_negative() {
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(
            a,
            AssetId::NativeEth,
            (-I256::from_raw(alloy_primitives::U256::from(100))),
        )]);
        assert_eq!(detect_outcome(&flow), OutcomeKind::NetNegative);
    }

    #[test]
    fn mixed() {
        let a = Address::ZERO;
        let b = Address::from([1u8; 20]);
        let token = Address::from([2u8; 20]);
        // One asset net positive, one asset net negative → Mixed.
        let flow = flow_from_nets(&[
            (
                a,
                AssetId::NativeEth,
                I256::from_raw(alloy_primitives::U256::from(100)),
            ),
            (
                b,
                AssetId::Erc20(token),
                (-I256::from_raw(alloy_primitives::U256::from(50))),
            ),
        ]);
        assert_eq!(detect_outcome(&flow), OutcomeKind::Mixed);
    }
}
