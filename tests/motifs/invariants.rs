//! Core invariants P1, P2, P4, P5, P6, P7, P8, P11 (`docs/motifs.md` §10.1).

use std::collections::BTreeSet;

use alloy_primitives::{Address, U256};

use paralens::enrichment::enriched_transfer::EnrichedTransfer;
use paralens::enrichment::TransferRef;
use paralens::execution_graph::causal::{CausalEdge, EdgeKind};
use paralens::execution_graph::cluster::{Cluster, ClusterId, TracePath};
use paralens::execution_graph::ExecutionGraph;
use paralens::motifs::{detect_motifs, types::{ClusterSpan, TopologicalMotif, TransferIndex}};
use paralens::reconstruction::attribution::CallType;
use paralens::reconstruction::movements::MovementSource;
use paralens::reconstruction::{AssetId, Transfer};

fn addr_byte(b: u8) -> Address {
    let mut a = [0u8; 20];
    a[19] = b;
    Address::from(a)
}

fn minimal_enriched(frame: usize) -> EnrichedTransfer {
    EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: frame,
        call_type: CallType::Call,
        caller: Address::ZERO,
        storage_owner: Address::ZERO,
        sighash: None,
        event_signature: None,
        hints: Default::default(),
    }
}

fn erc20_transfer(
    idx: usize,
    from: Address,
    to: Address,
    asset: Address,
    amount: U256,
    frame: usize,
) -> Transfer {
    Transfer {
        transfer_id: idx as u64,
        from,
        to,
        asset: AssetId::Erc20(asset),
        amount,
        execution_index: idx as u32,
        call_depth: 1,
        log_index: Some(idx as u32),
        trace_raw_index: None,
        frame_index: Some(frame),
        movement_source: MovementSource::Log,
        host_trace_depth: 1,
        execution_caller: from,
        origin_trace: vec![],
        origin_uncertain: false,
    }
}

/// Single cluster: actor `0x01` swaps token A -> token B with pool `0x02`.
#[test]
fn prop_binary_exchange_fixture() {
    let actor = addr_byte(1);
    let pool = addr_byte(2);
    let token_a = addr_byte(10);
    let token_b = addr_byte(11);

    let t0 = erc20_transfer(0, actor, pool, token_a, U256::from(100u64), 0);
    let t1 = erc20_transfer(1, pool, actor, token_b, U256::from(99u64), 1);
    let transfers = vec![t0, t1];

    let e0 = EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 0,
        call_type: CallType::Call,
        caller: actor,
        storage_owner: pool,
        sighash: None,
        event_signature: None,
        hints: Default::default(),
    };
    let e1 = EnrichedTransfer {
        transfer_ref: TransferRef(1),
        frame_index: 1,
        call_type: CallType::Call,
        caller: pool,
        storage_owner: pool,
        sighash: None,
        event_signature: None,
        hints: Default::default(),
    };
    let enriched = vec![e0, e1];

    let cluster = Cluster {
        id: ClusterId(0),
        trace_path_prefix: TracePath(vec![]),
        frame_span: (0, 2),
        transfer_refs: vec![TransferRef(0), TransferRef(1)],
        participating_addresses: [actor, pool].into_iter().collect(),
    };

    let graph = ExecutionGraph {
        clusters: vec![cluster],
        edges: vec![],
    };

    let index = TransferIndex::build(&graph, &transfers, &enriched, actor);
    let motifs = detect_motifs(&graph, &index);

    assert!(
        motifs.iter().any(|m| matches!(m, TopologicalMotif::BinaryExchange { .. })),
        "expected BinaryExchange, got {motifs:#?}"
    );

    // P1 coverage
    let covered: BTreeSet<_> = motifs
        .iter()
        .flat_map(|m| match m.span() {
            ClusterSpan::Single(id) => vec![id],
            ClusterSpan::Multi(v) => v,
        })
        .collect();
    assert!(covered.contains(&ClusterId(0)));

    // P2 determinism
    let a = detect_motifs(&graph, &index);
    let b = detect_motifs(&graph, &index);
    assert_eq!(a, b);

    // P4
    for m in &motifs {
        if let TopologicalMotif::BinaryExchange {
            asset_in,
            asset_out,
            ..
        } = m
        {
            assert_ne!(asset_in, asset_out);
        }
    }

    // P6 transfer refs
    for m in &motifs {
        for r in m.transfer_refs() {
            assert!(index.contains(*r));
        }
    }

    // P7
    for m in &motifs {
        assert_ne!(m.actor_set().primary, Address::ZERO);
    }

    // P8
    for m in &motifs {
        if let ClusterSpan::Multi(ids) = m.span() {
            let fm: Vec<_> = ids
                .iter()
                .map(|id| {
                    graph
                        .clusters
                        .iter()
                        .find(|c| c.id == *id)
                        .unwrap()
                        .frame_span
                        .0
                })
                .collect();
            assert!(fm.windows(2).all(|w| w[0] <= w[1]));
        }
    }

    // P11
    for m in &motifs {
        if let TopologicalMotif::AmbiguousFlow { reason, .. } = m {
            if let paralens::motifs::types::AmbiguityReason::Other { context } = reason {
                assert!(!context.is_empty());
            }
        }
    }
}

#[test]
fn prop_round_trip_delta_fixture() {
    let actor = addr_byte(1);
    let lender = addr_byte(2);
    let token = addr_byte(10);

    // Borrow in cluster 0 frame 0, repay in cluster 1 frame 1
    let t0 = erc20_transfer(0, lender, actor, token, U256::from(1000u64), 0);
    let t1 = erc20_transfer(1, actor, lender, token, U256::from(1005u64), 1);
    let transfers = vec![t0, t1];

    let mut e0 = minimal_enriched(0);
    e0.transfer_ref = TransferRef(0);
    e0.storage_owner = lender;
    let mut e1 = minimal_enriched(1);
    e1.transfer_ref = TransferRef(1);
    e1.storage_owner = lender;
    let enriched = vec![e0, e1];

    let c0 = Cluster {
        id: ClusterId(0),
        trace_path_prefix: TracePath(vec![]),
        frame_span: (0, 1),
        transfer_refs: vec![TransferRef(0)],
        participating_addresses: [actor, lender].into_iter().collect(),
    };
    let c1 = Cluster {
        id: ClusterId(1),
        trace_path_prefix: TracePath(vec![0]),
        frame_span: (1, 2),
        transfer_refs: vec![TransferRef(1)],
        participating_addresses: [actor, lender].into_iter().collect(),
    };

    let graph = ExecutionGraph {
        clusters: vec![c0, c1],
        edges: vec![CausalEdge {
            from: ClusterId(0),
            to: ClusterId(1),
            kind: EdgeKind::FrameContains,
        }],
    };

    let index = TransferIndex::build(&graph, &transfers, &enriched, actor);
    let motifs = detect_motifs(&graph, &index);

    for m in motifs {
        if let TopologicalMotif::RoundTrip {
            amount_received,
            amount_returned,
            delta,
            ..
        } = m
        {
            let expected = alloy_primitives::I256::checked_from_sign_and_abs(
                alloy_primitives::Sign::Positive,
                amount_returned - amount_received,
            )
            .unwrap();
            assert_eq!(delta, expected, "P5/P7 delta");
        }
    }
}

/// Split swap across sibling-like clusters linked only by `AssetHandoff` (no `FrameContains`
/// between the two transfer clusters). L4.5 must recover a single cross-cluster `BinaryExchange`.
#[test]
fn l4_5_binary_exchange_via_causal_handoff_edge() {
    let root_eoa = addr_byte(1);
    let router = addr_byte(3);
    let pool = addr_byte(2);
    let token_a = addr_byte(10);
    let token_b = addr_byte(11);

    let t0 = erc20_transfer(0, router, pool, token_a, U256::from(100u64), 0);
    let t1 = erc20_transfer(1, pool, router, token_b, U256::from(99u64), 1);
    let transfers = vec![t0, t1];

    let e0 = EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 0,
        call_type: CallType::Call,
        caller: router,
        storage_owner: pool,
        sighash: None,
        event_signature: None,
        hints: Default::default(),
    };
    let e1 = EnrichedTransfer {
        transfer_ref: TransferRef(1),
        frame_index: 1,
        call_type: CallType::Call,
        caller: pool,
        storage_owner: pool,
        sighash: None,
        event_signature: None,
        hints: Default::default(),
    };
    let enriched = vec![e0, e1];

    let c0 = Cluster {
        id: ClusterId(0),
        trace_path_prefix: TracePath(vec![0]),
        frame_span: (0, 1),
        transfer_refs: vec![TransferRef(0)],
        participating_addresses: [router, pool].into_iter().collect(),
    };
    let c1 = Cluster {
        id: ClusterId(1),
        trace_path_prefix: TracePath(vec![1]),
        frame_span: (1, 2),
        transfer_refs: vec![TransferRef(1)],
        participating_addresses: [router, pool].into_iter().collect(),
    };

    let graph = ExecutionGraph {
        clusters: vec![c0, c1],
        edges: vec![CausalEdge {
            from: ClusterId(0),
            to: ClusterId(1),
            kind: EdgeKind::AssetHandoff {
                asset: AssetId::Erc20(token_a),
                via: router,
            },
        }],
    };

    let index = TransferIndex::build(&graph, &transfers, &enriched, root_eoa);
    let motifs = detect_motifs(&graph, &index);

    let recovered = motifs.iter().find_map(|m| {
        if let TopologicalMotif::BinaryExchange {
            span,
            actor_set,
            transfer_refs,
            ..
        } = m
        {
            if span.is_cross_cluster() {
                return Some((actor_set.primary, transfer_refs.clone()));
            }
        }
        None
    });
    let (primary, refs) = recovered.expect("expected cross-cluster BinaryExchange from L4.5");
    assert_eq!(primary, root_eoa);
    assert_eq!(refs.len(), 2);
}
