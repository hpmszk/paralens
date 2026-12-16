use std::collections::BTreeSet;

use alloy_primitives::{Address, B256, U256};
use paralens_txn::l1_evidence::{Evidence, EvidenceTx};
use paralens_txn::l2_ledger::build_tvfg;
use paralens_txn::l2_ledger::tvfg::{EdgeId, TVFG};
use paralens_txn::l3_structure::{
    build_l3_structure, L3Structure, RefusalReason, StructuralPrimitive, StructuralPrimitiveKind,
};
use paralens_txn::reconstruction::attribution::{AttributedTransaction, DataQuality};
use paralens_txn::reconstruction::trace_rpc::ProviderId;
use paralens_txn::reconstruction::{
    AssetId, Movement, MovementOrigin, MovementSource, Movements, NonEconomicMovement,
};

pub fn addr(last: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = last;
    Address::from(b)
}

pub fn token(last: u8) -> AssetId {
    AssetId::Erc20(addr(last))
}

pub fn evidence(hash_byte: u8, movements: Vec<Movement>) -> Evidence {
    let tx = EvidenceTx {
        hash: B256::repeat_byte(hash_byte),
        from: addr(0x90),
        to: Some(addr(0x91)),
        chain_id: 1,
        block_number: 1,
    };
    let attribution = AttributedTransaction {
        tx_hash: tx.hash,
        provider_id: ProviderId::Custom("l3_primitives_test".to_string()),
        frames: Vec::new(),
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    };
    Evidence::from_parts(
        tx,
        Movements {
            economic: movements,
            non_economic: Vec::<NonEconomicMovement>::new(),
        },
        &attribution,
    )
}

pub fn movement(
    movement_id: u64,
    from: Address,
    to: Address,
    asset: AssetId,
    amount: u64,
    execution_index: u32,
    frame_index: usize,
) -> Movement {
    Movement {
        movement_id,
        from,
        to,
        asset,
        amount: U256::from(amount),
        execution_index,
        execution_caller: from,
        call_depth: 1,
        origin: MovementOrigin::TraceCall,
        log_index: Some(execution_index),
        trace_raw_index: Some(execution_index),
        frame_index: Some(frame_index),
        movement_source: MovementSource::Trace,
        host_trace_depth: 1,
        origin_trace: vec![frame_index as u32],
        origin_uncertain: false,
    }
}

pub fn analyze(evidence: &Evidence) -> (TVFG, L3Structure) {
    let tvfg = build_tvfg(evidence).expect("tvfg builds");
    let l3 = build_l3_structure(evidence, &tvfg);
    (tvfg, l3)
}

pub fn primitives_of_kind(
    l3: &L3Structure,
    kind: StructuralPrimitiveKind,
) -> Vec<&StructuralPrimitive> {
    l3.primitives
        .iter()
        .filter(|primitive| primitive.kind == kind)
        .collect()
}

pub fn assert_edge_to_leaf_invariant(tvfg: &TVFG, l3: &L3Structure) {
    assert_eq!(l3.scopes.edge_to_leaf.len(), tvfg.edges.len());
    let expected: BTreeSet<EdgeId> = tvfg.edges.iter().map(|edge| edge.id).collect();
    let actual: BTreeSet<EdgeId> = l3.scopes.edge_to_leaf.keys().copied().collect();
    assert_eq!(actual, expected);
    for (edge_id, scope_id) in &l3.scopes.edge_to_leaf {
        let scope = &l3.scopes.scopes[scope_id];
        assert!(
            scope.edge_ids.contains(edge_id),
            "edge_to_leaf maps edge {edge_id} to scope {scope_id}, but scope does not own it"
        );
    }
}

pub fn assert_ordered_edges_sorted(tvfg: &TVFG, primitives: &[&StructuralPrimitive]) {
    for primitive in primitives {
        let executions: Vec<u32> = primitive
            .ordered_edges
            .iter()
            .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
            .collect();
        let mut sorted = executions.clone();
        sorted.sort_unstable();
        assert_eq!(
            executions, sorted,
            "primitive {:?} ordered_edges must be execution sorted",
            primitive.kind
        );
        let edge_set: BTreeSet<EdgeId> = primitive.edge_ids.iter().copied().collect();
        for edge_id in &primitive.ordered_edges {
            assert!(
                edge_set.contains(edge_id),
                "ordered edge {edge_id} must be in primitive.edge_ids"
            );
        }
    }
}

pub fn residual_with_reason(l3: &L3Structure, reason: RefusalReason) -> bool {
    l3.primitives.iter().any(|primitive| {
        primitive.kind == StructuralPrimitiveKind::Residual
            && primitive.refusal_reasons.contains(&reason)
    })
}

pub fn primitive_count(l3: &L3Structure, kind: StructuralPrimitiveKind) -> usize {
    l3.primitives
        .iter()
        .filter(|primitive| primitive.kind == kind)
        .count()
}
