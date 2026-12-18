//! TEST-L2-EDGE-* — edge construction, ordering, and flow stats (see `tests/docs/L3_TESTING.md` §2.2).

use alloy_primitives::{address, b256, U256};

use super::common::{
    addr_byte, assert_counterparties_complete, assert_execution_indices_dense_unique,
    assert_tvfg_built, attributed_from_raw, attributed_tx, evidence_from_parts, evidence_from_raw,
    frame, minimal_tx, movement_erc20_log, movement_trace, raw_tx_base, topic_addr,
    WETH_DEPOSIT_TOPIC0, WETH_WITHDRAWAL_TOPIC0,
};
use paralens_txn::l2_ledger::tvfg::AssetKind;
use paralens_txn::reconstruction::{AssetId, MovementSource, RawLog, RawTrace};

/// **TEST-L2-EDGE-001** — for log-sourced economic edges, provenance fields required by L2 are
/// populated when L1 supplies them (canonical attributed fixture).
#[test]
fn test_l2_edge_001_log_sourced_edge_provenance_completeness() {
    let token = addr_byte(0xee);
    let from_a = addr_byte(0x11);
    let to_a = addr_byte(0x22);
    let from_b = addr_byte(0x33);
    let to_b = addr_byte(0x44);
    let evidence = evidence_from_parts(
        minimal_tx(0x55, 1),
        vec![
            movement_erc20_log(1, from_a, to_a, token, 9, 0, 0, 0),
            movement_erc20_log(2, from_b, to_b, token, 11, 1, 10, 1),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);

    for edge in &tvfg.edges {
        if edge.provenance.source != MovementSource::Log {
            continue;
        }
        assert!(
            edge.provenance.log_index.is_some(),
            "log-sourced edge must carry log_index"
        );
        assert!(
            edge.provenance.frame_index.is_some(),
            "log-sourced edge must carry frame_index in canonical fixture"
        );
        assert!(
            edge.provenance.emitter.is_some(),
            "L2 always attaches emitter from execution_caller"
        );
    }
}

/// **TEST-L2-EDGE-002** — trace-sourced native ETH: `source: Trace`, no `log_index`, trace path
/// present.
#[test]
fn test_l2_edge_002_trace_sourced_native_eth_provenance() {
    let root = address!("1000000000000000000000000000000000000000");
    let child = address!("2000000000000000000000000000000000000000");
    let hash = b256!("0606060606060606060606060606060606060606060606060606060606060606");
    let raw = raw_tx_base(
        hash,
        root,
        Some(child),
        U256::ZERO,
        Vec::new(),
        vec![
            RawTrace {
                frame_index: 0,
                from: root,
                to: Some(child),
                value: U256::ZERO,
                trace_address: Vec::new(),
                error: None,
                trace_type: Some("call".to_string()),
                call_type: Some("call".to_string()),
                created_address: None,
                author: None,
                reward_type: None,
                refund_address: None,
                balance: None,
            },
            RawTrace {
                frame_index: 1,
                from: child,
                to: Some(root),
                value: U256::from(7u64),
                trace_address: vec![0],
                error: None,
                trace_type: Some("call".to_string()),
                call_type: Some("call".to_string()),
                created_address: None,
                author: None,
                reward_type: None,
                refund_address: None,
                balance: None,
            },
        ],
    );
    let attr = attributed_tx(
        hash,
        vec![
            frame(0, None, 1, root, Some(child), U256::ZERO),
            frame(1, Some(0), 2, child, Some(root), U256::from(7u64)),
        ],
        Vec::new(),
    );
    let evidence = evidence_from_raw(&raw, &attr, 1);
    let tvfg = assert_tvfg_built(&evidence);

    let eth_edges: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|e| e.asset_kind == AssetKind::Native)
        .collect();
    assert_eq!(eth_edges.len(), 1);
    let e = eth_edges[0];
    assert_eq!(e.provenance.source, MovementSource::Trace);
    assert!(e.provenance.log_index.is_none());
    assert!(
        !e.provenance.trace_address.is_empty(),
        "native trace leg must retain a non-empty trace path when anchored to a call frame"
    );
}

/// **TEST-L2-EDGE-003** — execution indices form a unique dense timeline (matches movement merge).
#[test]
fn test_l2_edge_003_execution_ordering_globally_monotone_unique() {
    let token = addr_byte(0xab);
    let a = addr_byte(0xa1);
    let b = addr_byte(0xb2);
    let c = addr_byte(0xc3);
    let evidence = evidence_from_parts(
        minimal_tx(0x07, 1),
        vec![
            movement_trace(10, a, b, AssetId::Erc20(token), 1, 0),
            movement_erc20_log(11, b, c, token, 2, 1, 5, 0),
            movement_trace(12, c, a, AssetId::NativeEth, 3, 2),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);
    assert_execution_indices_dense_unique(&tvfg);
}

/// **TEST-L2-EDGE-004** — flash borrow + repay remain **two** edges (no netting / elimination).
#[test]
fn test_l2_edge_004_flash_borrow_and_repay_are_distinct_edges() {
    let vault = addr_byte(0x70);
    let user = addr_byte(0x71);
    let usdc = addr_byte(0x80);
    let loan = 1_000_000u64;
    let evidence = evidence_from_parts(
        super::common::minimal_tx(0x08, 1),
        vec![
            movement_trace(100, vault, user, AssetId::Erc20(usdc), loan, 0),
            movement_trace(101, user, vault, AssetId::Erc20(usdc), loan, 1),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);

    assert_eq!(
        tvfg.edges.len(),
        2,
        "borrow and repay must both appear; netting would collapse accounting"
    );
    let lane = tvfg.edges[0].asset;
    assert_eq!(tvfg.edges[1].asset, lane);
    assert_eq!(tvfg.edges[0].amount, U256::from(loan));
    assert_eq!(tvfg.edges[1].amount, U256::from(loan));
}

/// **TEST-L2-EDGE-005** — WETH `deposit()`: native leg (trace/tx-value class) + WETH mint leg (log).
#[test]
fn test_l2_edge_005_weth_deposit_synthetic_edges() {
    let weth = address!("c02aaa39b223fe8d0a0e5c4f27ead9083c756cc2");
    let user = address!("1111111111111111111111111111111111111111");
    let hash = b256!("0707070707070707070707070707070707070707070707070707070707070707");
    let wad = U256::from(1000u64);
    let deposit_log = RawLog {
        address: weth,
        topics: vec![WETH_DEPOSIT_TOPIC0, topic_addr(user)],
        data: wad.to_be_bytes::<32>().to_vec(),
        log_index: 3,
    };
    let raw = raw_tx_base(
        hash,
        user,
        Some(weth),
        wad,
        vec![deposit_log.clone()],
        Vec::new(),
    );
    let attr = attributed_tx(
        hash,
        vec![frame(0, None, 1, user, Some(weth), wad)],
        vec![attributed_from_raw(&deposit_log, 0)],
    );
    let evidence = evidence_from_raw(&raw, &attr, 1);
    let tvfg = assert_tvfg_built(&evidence);
    assert_eq!(evidence.movements.economic.len(), 2);
    assert_eq!(tvfg.edges.len(), 2);

    let native: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|e| e.asset_kind == AssetKind::Native)
        .collect();
    let weth_mint: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|e| e.asset_kind == AssetKind::Erc20 && e.mint)
        .collect();
    assert_eq!(native.len(), 1);
    assert_eq!(weth_mint.len(), 1);
    let n = native[0];
    assert!(
        !n.burn,
        "sending ETH into WETH must not be classified as burn"
    );
    assert_eq!(n.provenance.source, MovementSource::Trace);
    let w = weth_mint[0];
    assert_eq!(w.provenance.source, MovementSource::Log);
    assert!(w.provenance.log_index.is_some());
}

/// **TEST-L2-EDGE-006** — WETH `withdraw`: WETH burn log + native ETH received (trace leg).
#[test]
fn test_l2_edge_006_weth_withdrawal_synthetic_edges() {
    let weth = address!("c02aaa39b223fe8d0a0e5c4f27ead9083c756cc2");
    let user = address!("2222222222222222222222222222222222222222");
    let hash = b256!("0808080808080808080808080808080808080808080808080808080808080808");
    let wad = U256::from(500u64);
    let withdraw_log = RawLog {
        address: weth,
        topics: vec![WETH_WITHDRAWAL_TOPIC0, topic_addr(user)],
        data: wad.to_be_bytes::<32>().to_vec(),
        log_index: 5,
    };
    let traces = vec![
        RawTrace {
            frame_index: 0,
            from: user,
            to: Some(weth),
            value: U256::ZERO,
            trace_address: Vec::new(),
            error: None,
            trace_type: Some("call".to_string()),
            call_type: Some("call".to_string()),
            created_address: None,
            author: None,
            reward_type: None,
            refund_address: None,
            balance: None,
        },
        RawTrace {
            frame_index: 1,
            from: weth,
            to: Some(user),
            value: wad,
            trace_address: vec![0],
            error: None,
            trace_type: Some("call".to_string()),
            call_type: Some("call".to_string()),
            created_address: None,
            author: None,
            reward_type: None,
            refund_address: None,
            balance: None,
        },
    ];
    let raw = raw_tx_base(
        hash,
        user,
        Some(weth),
        U256::ZERO,
        vec![withdraw_log.clone()],
        traces,
    );
    let attr = attributed_tx(
        hash,
        vec![
            frame(0, None, 1, user, Some(weth), U256::ZERO),
            frame(1, Some(0), 2, weth, Some(user), wad),
        ],
        vec![attributed_from_raw(&withdraw_log, 1)],
    );
    let evidence = evidence_from_raw(&raw, &attr, 1);
    let tvfg = assert_tvfg_built(&evidence);
    assert_eq!(evidence.movements.economic.len(), 2);
    assert_eq!(tvfg.edges.len(), 2);

    let weth_burn: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|e| e.asset_kind == AssetKind::Erc20 && e.burn)
        .collect();
    let native_in: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|e| e.asset_kind == AssetKind::Native)
        .collect();
    assert_eq!(weth_burn.len(), 1);
    assert_eq!(native_in.len(), 1);
    assert_eq!(native_in[0].provenance.source, MovementSource::Trace);
}

/// **TEST-L2-EDGE-007** — `flow_stats[*].counterparties` lists all direct counterparties per lane.
#[test]
fn test_l2_edge_007_flow_stats_counterparties_populated() {
    let evidence = evidence_from_parts(
        super::common::minimal_tx(0x09, 1),
        vec![
            movement_trace(
                1,
                addr_byte(0x1),
                addr_byte(0x2),
                AssetId::Erc20(addr_byte(0xf0)),
                4,
                0,
            ),
            movement_erc20_log(
                2,
                addr_byte(0x2),
                addr_byte(0x3),
                addr_byte(0xf0),
                8,
                1,
                1,
                0,
            ),
        ],
        Vec::new(),
    );
    let tvfg = assert_tvfg_built(&evidence);
    assert_counterparties_complete(&tvfg);
}
