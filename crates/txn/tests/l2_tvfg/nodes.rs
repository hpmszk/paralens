//! TEST-L2-NODE-* — node construction (see `tests/docs/L3_TESTING.md` §2.1).

use std::collections::BTreeSet;

use alloy_primitives::Address;

use super::common::{
    addr_byte, assert_tvfg_built, evidence_from_parts, expected_node_deltas, minimal_tx,
    movement_trace,
};
use paralens_txn::l2_ledger::{BURN_SINK_ADDRESS, MINT_SOURCE_ADDRESS};
use paralens_txn::reconstruction::AssetId;

/// **TEST-L2-NODE-001** — one `Node` per address; `by_address` has no duplicate keys (same
/// address appearing on multiple transfers still maps once).
#[test]
fn test_l2_node_001_deduplication_of_addresses_across_edges() {
    let alice = addr_byte(0xAA);
    let bob = addr_byte(0xBB);
    let token = addr_byte(0xCC);
    let tx = minimal_tx(0x42, 1);
    let evidence = evidence_from_parts(
        tx,
        vec![
            movement_trace(1, alice, bob, AssetId::Erc20(token), 100, 0),
            movement_trace(2, bob, alice, AssetId::Erc20(token), 40, 1),
            movement_trace(3, alice, bob, AssetId::NativeEth, 2, 2),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);

    assert_eq!(
        tvfg.by_address.len(),
        tvfg.nodes.len(),
        "by_address must cover each node exactly once"
    );
    let edges_touching_alice = tvfg
        .edges
        .iter()
        .filter(|e| tvfg.nodes[&e.from].address == alice || tvfg.nodes[&e.to].address == alice)
        .count();
    assert!(
        edges_touching_alice >= 2,
        "fixture must reuse alice on multiple edges; got {edges_touching_alice}"
    );
    for (addr, nid) in &tvfg.by_address {
        assert_eq!(tvfg.nodes[nid].address, *addr);
    }
}

/// **TEST-L2-NODE-002** — sentinel `mint_source` / `burn_sink` node addresses are fixed and do
/// not collide with real participant addresses from movements.
#[test]
fn test_l2_node_002_mint_source_and_burn_sink_are_sentinels_only() {
    let alice = addr_byte(0x10);
    let token = addr_byte(0x20);
    let tx = minimal_tx(0x43, 1);
    let evidence = evidence_from_parts(
        tx,
        vec![
            // mint-style from zero
            movement_trace(1, Address::ZERO, alice, AssetId::Erc20(token), 50, 0),
            // burn-style to zero
            movement_trace(2, alice, Address::ZERO, AssetId::Erc20(token), 10, 1),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);

    assert_eq!(
        tvfg.nodes[&tvfg.mint_source].address, MINT_SOURCE_ADDRESS,
        "mint_source node must use the sentinel address (…0001)"
    );
    assert_eq!(
        tvfg.nodes[&tvfg.burn_sink].address, BURN_SINK_ADDRESS,
        "burn_sink node must use the sentinel address (…0002)"
    );

    let real: BTreeSet<Address> = evidence
        .movements
        .economic
        .iter()
        .flat_map(|m| [m.from, m.to])
        .filter(|a| *a != Address::ZERO)
        .collect();
    assert!(
        !real.contains(&MINT_SOURCE_ADDRESS),
        "real transfer addresses must never equal mint_source sentinel"
    );
    assert!(
        !real.contains(&BURN_SINK_ADDRESS),
        "real transfer addresses must never equal burn_sink sentinel"
    );
}

/// **TEST-L2-NODE-003** — per-node `delta[asset]` matches the sum of signed edge amounts implied
/// by inbound/outbound edges (same accounting rules as `build_tvfg`).
#[test]
fn test_l2_node_003_node_delta_matches_edge_sum() {
    let tx = minimal_tx(0x44, 1);
    let token = addr_byte(0x99);
    let u = addr_byte(0x01);
    let v = addr_byte(0x02);
    let evidence = evidence_from_parts(
        tx,
        vec![
            movement_trace(1, u, v, AssetId::Erc20(token), 100, 0),
            movement_trace(2, Address::ZERO, v, AssetId::Erc20(token), 7, 1),
            movement_trace(3, u, Address::ZERO, AssetId::Erc20(token), 3, 2),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);
    let expected = expected_node_deltas(&tvfg);
    for (nid, node) in &tvfg.nodes {
        assert_eq!(node.delta, expected[nid], "delta mismatch for node {}", nid);
    }
}
