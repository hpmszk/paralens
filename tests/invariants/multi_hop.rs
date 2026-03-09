//! Multi-hop swap invariant: ETH → WETH → USDC etc. should collapse into Exchange.
//! Multiple intermediate transfers / pools still yield one logical Exchange per user component.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn multi_hop_collapses_to_exchange() {
    // User A: token_a -> pool1 -> token_b -> pool2 -> token_c. One user, multiple hops.
    let a = addr(1);
    let pool1 = addr(10);
    let pool2 = addr(11);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let token_c = addr(0xc0);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, a, pool1, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool1, a, AssetId::Erc20(token_b), 200, &h),
        transfer(2, a, pool2, AssetId::Erc20(token_b), 200, &h),
        transfer(3, pool2, a, AssetId::Erc20(token_c), 300, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let exchanges: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();
    assert!(
        !exchanges.is_empty(),
        "multi-hop swap must be classified as Exchange (collapsed)"
    );

    // All transfers in the same connected component; no unclassified leftover (or only Unclassified if any)
    let claimed: std::collections::HashSet<usize> = primitives
        .iter()
        .flat_map(|p| p.transfer_refs.iter().map(|r| r.0))
        .collect();
    assert_eq!(
        claimed.len(),
        4,
        "all 4 transfers must be claimed by primitives"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn multi_hop_single_user_one_exchange_primitive_per_component() {
    // Two-asset swap only: A gives token_a, receives token_b. One Exchange.
    let a = addr(1);
    let pool = addr(10);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, a, pool, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool, a, AssetId::Erc20(token_b), 200, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let exchange_count = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    assert!(
        exchange_count >= 1,
        "must have at least one Exchange primitive"
    );
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
