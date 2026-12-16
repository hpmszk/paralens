//! TEST-L2-LANE-* — asset / lane identity (see `tests/docs/L3_TESTING.md` §2.3).

use alloy_primitives::U256;

use super::common::{
    addr_byte, assert_tvfg_built, attributed_from_raw, attributed_tx, erc1155_single_log,
    evidence_from_parts, evidence_from_raw, frame, movement_erc20_log, movement_trace, raw_tx_base,
};
use paralens_txn::reconstruction::AssetId;

/// **TEST-L2-LANE-001** — lane id is amount-independent: two ERC-20 transfers of the same token
/// with different sizes share an `edge.asset` lane id.
#[test]
fn test_l2_lane_001_same_token_different_amounts_same_lane() {
    let tok = addr_byte(0x5a);
    let a = addr_byte(0xa0);
    let b = addr_byte(0xb0);
    let evidence = evidence_from_parts(
        super::common::minimal_tx(0xaa, 1),
        vec![
            movement_trace(1, a, b, AssetId::Erc20(tok), 1, 0),
            movement_trace(2, b, a, AssetId::Erc20(tok), 9_999_999, 1),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);
    assert_eq!(tvfg.edges.len(), 2);
    assert_eq!(tvfg.edges[0].asset, tvfg.edges[1].asset);
}

/// **TEST-L2-LANE-002** — different token contracts never share an `edge.asset` lane id.
#[test]
fn test_l2_lane_002_distinct_tokens_distinct_lanes() {
    let t1 = addr_byte(0x61);
    let t2 = addr_byte(0x62);
    let u = addr_byte(0xc1);
    let v = addr_byte(0xc2);
    let evidence = evidence_from_parts(
        super::common::minimal_tx(0xbb, 1),
        vec![
            movement_trace(1, u, v, AssetId::Erc20(t1), 100, 0),
            movement_erc20_log(2, v, u, t2, 100, 1, 0, 0),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);
    assert_ne!(tvfg.edges[0].asset, tvfg.edges[1].asset);
}

/// **TEST-L2-LANE-003** — ERC-1155 lanes are `(contract, token_id)`, not contract alone.
#[test]
fn test_l2_lane_003_erc1155_lane_includes_token_id() {
    use alloy_primitives::{address, b256};

    let contract = address!("3333333333333333333333333333333333333333");
    let op = address!("4444444444444444444444444444444444444444");
    let from = address!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let to = address!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let hash = b256!("0909090909090909090909090909090909090909090909090909090909090909");

    let id_a = U256::from(7u32);
    let id_b = U256::from(8u32);
    let l1 = erc1155_single_log(contract, from, to, op, id_a, U256::from(1u64), 0);
    let l2 = erc1155_single_log(contract, from, to, op, id_b, U256::from(2u64), 1);

    let raw = raw_tx_base(
        hash,
        address!("1000000000000000000000000000000000000000"),
        Some(contract),
        U256::ZERO,
        vec![l1.clone(), l2.clone()],
        Vec::new(),
    );
    let attr = attributed_tx(
        hash,
        vec![frame(
            0,
            None,
            1,
            address!("1000000000000000000000000000000000000000"),
            Some(contract),
            U256::ZERO,
        )],
        vec![attributed_from_raw(&l1, 0), attributed_from_raw(&l2, 0)],
    );
    let evidence = evidence_from_raw(&raw, &attr, 1);
    let tvfg = assert_tvfg_built(&evidence);
    assert_eq!(tvfg.edges.len(), 2);
    assert_ne!(
        tvfg.edges[0].asset, tvfg.edges[1].asset,
        "two ERC-1155 token ids under one contract must yield distinct lanes"
    );
}
