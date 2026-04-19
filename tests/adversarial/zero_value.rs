//! Zero-value transfers: amount = 0. Engine L1 skips zero-amount logs; at transfer level we test
//! that if zero-amount transfers are present (e.g. from another source), classifier doesn't break.

use super::helpers::{
    assert_total_delta_equals_primitive_delta, flow_and_primitives, transfer, tx_hash,
};
use paralens::engine::{movement_id_synthetic, AssetId, MovementSource};
use paralens::Transfer;

#[test]
fn zero_value_transfer_in_flow_invariant_still_holds() {
    let a = super::helpers::addr(1);
    let b = super::helpers::addr(2);
    let token = super::helpers::addr(0xaa);
    let h = tx_hash(1);

    // One normal transfer, one zero-value. Flow still well-defined; primitives must cover.
    let transfers: Vec<Transfer> = vec![
        transfer(0, a, b, AssetId::Erc20(token), 100, &h),
        Transfer {
            transfer_id: movement_id_synthetic(&h, 1),
            from: b,
            to: a,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::ZERO,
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

    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_total_delta_equals_primitive_delta(&flow, &transfers, &primitives);
}
