//! Shared fixtures and invariant helpers for L2 TVFG tests.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256, I256, U256};

use paralens_txn::l1_evidence::{Evidence, EvidenceTx};
use paralens_txn::l2_ledger::build_tvfg;
use paralens_txn::l2_ledger::tvfg::{LaneId, NodeId, TVFG};
use paralens_txn::reconstruction::attribution::{
    AttributedLog, AttributedTransaction, CallType, DataQuality, ExecutionFrame,
};
use paralens_txn::reconstruction::trace_rpc::ProviderId;
use paralens_txn::reconstruction::{
    reconstruct_movements, split_economic_movements, AssetId, Movement, MovementOrigin,
    MovementSource, Movements, NonEconomicMovement, RawLog, RawTrace, RawTransaction,
};

/// ERC-1155 TransferSingle topic0 (same as engine `ERC1155_TRANSFER_SINGLE_TOPIC0`).
pub const ERC1155_TRANSFER_SINGLE_TOPIC0: [u8; 32] = [
    0xc3, 0xcd, 0xa7, 0x20, 0x27, 0x3e, 0x15, 0xe3, 0xe8, 0xc2, 0xeb, 0x16, 0x45, 0x79, 0x03, 0x69,
    0xe7, 0xbc, 0x82, 0x82, 0x93, 0x9d, 0x8a, 0xc1, 0x17, 0x74, 0x3e, 0x7d, 0x25, 0x0e, 0xe4, 0xf2,
];

/// WETH9 `Deposit(address,uint256)` topic0.
pub const WETH_DEPOSIT_TOPIC0: [u8; 32] = [
    0xe1, 0xff, 0xfc, 0xc4, 0x92, 0x3d, 0x04, 0xb5, 0x59, 0xf4, 0xd2, 0x9a, 0x8b, 0xfc, 0x6c, 0xda,
    0x04, 0xeb, 0x5b, 0x0d, 0x3c, 0x46, 0x07, 0x51, 0xc2, 0x40, 0x2c, 0x5c, 0x5c, 0xc9, 0x10, 0x9c,
];

/// WETH9 `Withdrawal(address,uint256)` topic0.
pub const WETH_WITHDRAWAL_TOPIC0: [u8; 32] = [
    0x7f, 0xcf, 0x53, 0x2c, 0x15, 0xf0, 0xa6, 0xdb, 0x0b, 0xd6, 0xd0, 0xe0, 0x38, 0xbe, 0xa7, 0x1d,
    0x30, 0xd8, 0x08, 0xc7, 0xd9, 0x8c, 0xb3, 0xbf, 0x72, 0x68, 0xa9, 0x5b, 0xf5, 0x08, 0x1b, 0x65,
];

pub fn addr_byte(last: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = last;
    Address::from(b)
}

pub fn empty_attribution(tx_hash: B256) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash,
        provider_id: ProviderId::Custom("l2_tvfg_test".to_string()),
        frames: Vec::new(),
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

pub fn evidence_from_parts(
    tx: EvidenceTx,
    economic: Vec<Movement>,
    non_economic: Vec<NonEconomicMovement>,
) -> Evidence {
    let attribution = empty_attribution(tx.hash);
    Evidence::from_parts(
        tx,
        Movements {
            economic,
            non_economic,
        },
        &attribution,
    )
}

pub fn minimal_tx(hash_byte: u8, chain_id: u64) -> EvidenceTx {
    let mut h = [0u8; 32];
    h[0] = hash_byte;
    EvidenceTx {
        hash: B256::from(h),
        from: addr_byte(0x90),
        to: Some(addr_byte(0x91)),
        chain_id,
        block_number: 1,
    }
}

/// Recomputes `node.delta` from edges using the same rules as `build_tvfg` (mint_source /
/// burn_sink do not receive the usual from/to delta adjustments).
pub fn expected_node_deltas(tvfg: &TVFG) -> BTreeMap<NodeId, BTreeMap<LaneId, I256>> {
    let mut out: BTreeMap<NodeId, BTreeMap<LaneId, I256>> = BTreeMap::new();
    for nid in tvfg.nodes.keys() {
        out.insert(*nid, BTreeMap::new());
    }
    for edge in &tvfg.edges {
        let amt = I256::try_from(edge.amount).expect("amount fits i256");
        if edge.from != tvfg.mint_source {
            let m = out.entry(edge.from).or_default();
            let cur = m.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            m.insert(edge.asset, cur.checked_sub(amt).expect("delta sub"));
        }
        if edge.to != tvfg.burn_sink {
            let m = out.entry(edge.to).or_default();
            let cur = m.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            m.insert(edge.asset, cur.checked_add(amt).expect("delta add"));
        }
    }
    for m in out.values_mut() {
        m.retain(|_, v| !v.is_zero());
    }
    out
}

pub fn assert_tvfg_built(evidence: &Evidence) -> TVFG {
    build_tvfg(evidence).expect("tvfg must build")
}

pub fn movement_trace(
    movement_id: u64,
    from: Address,
    to: Address,
    asset: AssetId,
    amount: u64,
    execution_index: u32,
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
        log_index: None,
        trace_raw_index: Some(execution_index),
        frame_index: Some(1),
        movement_source: MovementSource::Trace,
        host_trace_depth: 1,
        origin_trace: vec![0],
        origin_uncertain: false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn movement_erc20_log(
    movement_id: u64,
    from: Address,
    to: Address,
    token: Address,
    amount: u64,
    execution_index: u32,
    log_index: u32,
    frame_index: usize,
) -> Movement {
    Movement {
        movement_id,
        from,
        to,
        asset: AssetId::Erc20(token),
        amount: U256::from(amount),
        execution_index,
        execution_caller: token,
        call_depth: 1,
        origin: MovementOrigin::Erc20TransferLog,
        log_index: Some(log_index),
        trace_raw_index: None,
        frame_index: Some(frame_index),
        movement_source: MovementSource::Log,
        host_trace_depth: 1,
        origin_trace: vec![0],
        origin_uncertain: false,
    }
}

pub fn topic_addr(a: Address) -> [u8; 32] {
    let mut t = [0u8; 32];
    t[12..32].copy_from_slice(a.as_slice());
    t
}

pub fn erc1155_single_log(
    contract: Address,
    from: Address,
    to: Address,
    operator: Address,
    token_id: U256,
    amount: U256,
    log_index: u32,
) -> RawLog {
    RawLog {
        address: contract,
        topics: vec![
            ERC1155_TRANSFER_SINGLE_TOPIC0,
            topic_addr(operator),
            topic_addr(from),
            topic_addr(to),
        ],
        data: {
            let mut v = Vec::with_capacity(64);
            v.extend_from_slice(&token_id.to_be_bytes::<32>());
            v.extend_from_slice(&amount.to_be_bytes::<32>());
            v
        },
        log_index,
    }
}

pub fn attributed_from_raw(log: &RawLog, frame_index: usize) -> AttributedLog {
    AttributedLog {
        log_index: log.log_index,
        frame_index,
        address: log.address,
        topics: log.topics.iter().copied().map(B256::from).collect(),
        data: log.data.clone(),
    }
}

pub fn frame(
    frame_index: usize,
    parent_index: Option<usize>,
    depth: u16,
    from: Address,
    to: Option<Address>,
    value: U256,
) -> ExecutionFrame {
    ExecutionFrame {
        frame_index,
        parent_index,
        trace_address: match parent_index {
            Some(_) => vec![frame_index.saturating_sub(1).min(1_000_000) as u32],
            None => Vec::new(),
        },
        child_ordinal: frame_index.saturating_sub(1).min(1_000_000) as u32,
        depth,
        call_type: if frame_index == 0 {
            CallType::TopLevel
        } else {
            CallType::Call
        },
        from,
        to,
        value,
        sighash: None,
        gas_used: 0,
        error: None,
    }
}

pub fn evidence_from_raw(
    raw: &RawTransaction,
    attr: &AttributedTransaction,
    chain_id: u64,
) -> Evidence {
    let movements_vec = reconstruct_movements(raw, attr);
    let movements = split_economic_movements(movements_vec);
    let tx = EvidenceTx {
        hash: raw.hash,
        from: raw.from,
        to: raw.to,
        chain_id,
        block_number: raw.block_number,
    };
    Evidence::from_parts(tx, movements, attr)
}

pub fn attributed_tx(
    tx_hash: B256,
    frames: Vec<ExecutionFrame>,
    logs: Vec<AttributedLog>,
) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash,
        provider_id: ProviderId::Custom("l2_tvfg_test".to_string()),
        frames,
        attributed_logs: logs,
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

pub fn raw_tx_base(
    hash: B256,
    from: Address,
    to: Option<Address>,
    value: U256,
    logs: Vec<RawLog>,
    traces: Vec<RawTrace>,
) -> RawTransaction {
    RawTransaction {
        hash,
        block_number: 1,
        tx_index: 0,
        from,
        to,
        value,
        gas_used: U256::from(21_000u64),
        effective_gas_price: U256::from(1u64),
        base_fee: None,
        miner: None,
        status: 1,
        logs,
        traces,
    }
}

/// Sorted execution indices are dense `0..n-1` and unique (matches `timeline::rebuild_movements`).
pub fn assert_execution_indices_dense_unique(tvfg: &TVFG) {
    let n = tvfg.edges.len();
    let mut got: Vec<u32> = tvfg
        .edges
        .iter()
        .map(|e| e.provenance.execution_index)
        .collect();
    got.sort_unstable();
    let expected: Vec<u32> = (0..n as u32).collect();
    assert_eq!(
        got,
        expected,
        "execution_index must be globally unique and dense 0..{}",
        n.saturating_sub(1)
    );
}

pub fn assert_counterparties_complete(tvfg: &TVFG) {
    for node in tvfg.nodes.values() {
        let mut expected: BTreeMap<LaneId, BTreeSet<NodeId>> = BTreeMap::new();
        for edge in &tvfg.edges {
            if edge.from == node.id {
                expected.entry(edge.asset).or_default().insert(edge.to);
            }
            if edge.to == node.id {
                expected.entry(edge.asset).or_default().insert(edge.from);
            }
        }
        for (lane, stats) in &node.flow_stats {
            assert!(
                !stats.counterparties.is_empty(),
                "node {} must have counterparties on lane {:?} when flow_stats recorded",
                node.id,
                lane
            );
            assert_eq!(
                stats.counterparties,
                expected.get(lane).cloned().unwrap_or_default(),
                "counterparties mismatch node {} lane {:?}",
                node.id,
                lane
            );
        }
    }
}
