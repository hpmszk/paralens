//! Evidence / movement helpers for L3 scope-tree tests only.

use alloy_primitives::{Address, B256, U256};

use paralens_txn::l1_evidence::{Evidence, EvidenceTx};
use paralens_txn::l2_ledger::build_tvfg;
use paralens_txn::l2_ledger::tvfg::TVFG;
use paralens_txn::reconstruction::attribution::{AttributedTransaction, DataQuality};
use paralens_txn::reconstruction::trace_rpc::ProviderId;
use paralens_txn::reconstruction::{
    Movement, MovementOrigin, MovementSource, Movements, NonEconomicMovement,
};

pub fn addr_byte(last: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = last;
    Address::from(b)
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

pub fn empty_attribution(tx_hash: B256) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash,
        provider_id: ProviderId::Custom("l3_scope_test".to_string()),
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

#[allow(clippy::too_many_arguments)]
pub fn movement_erc20_log_frame(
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
        asset: paralens_txn::reconstruction::AssetId::Erc20(token),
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

/// Native / trace-style movement with an explicit frame (for frame-level scopes).
pub fn movement_trace_frame(
    movement_id: u64,
    from: Address,
    to: Address,
    asset: paralens_txn::reconstruction::AssetId,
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
        log_index: None,
        trace_raw_index: Some(execution_index),
        frame_index: Some(frame_index),
        movement_source: MovementSource::Trace,
        host_trace_depth: 1,
        origin_trace: vec![0],
        origin_uncertain: false,
    }
}

/// Economic edge with no frame (lands on root scope directly).
pub fn movement_trace_no_frame(
    movement_id: u64,
    from: Address,
    to: Address,
    asset: paralens_txn::reconstruction::AssetId,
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
        call_depth: 0,
        origin: MovementOrigin::TraceCall,
        log_index: None,
        trace_raw_index: Some(execution_index),
        frame_index: None,
        movement_source: MovementSource::Trace,
        host_trace_depth: 0,
        origin_trace: Vec::new(),
        origin_uncertain: false,
    }
}

pub fn tvfg(evidence: &Evidence) -> TVFG {
    build_tvfg(evidence).expect("tvfg must build")
}
