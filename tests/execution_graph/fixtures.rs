use alloy_primitives::{Address, B256, U256};
use paralens::enrichment::enriched_transfer::CallType;
use paralens::enrichment::{EnrichedTransfer, ProtocolHints, TransferRef};
use paralens::execution_graph::call_trace::CallTrace;
use paralens::reconstruction::attribution::{AttributedTransaction, DataQuality, ExecutionFrame};
use paralens::reconstruction::trace_rpc::ProviderId;
use paralens::reconstruction::{AssetId, MovementSource, Transfer};

pub fn addr(byte: u8) -> Address {
    let mut raw = [0u8; 20];
    raw[19] = byte;
    Address::from(raw)
}

pub fn frame(frame_index: usize, trace_address: Vec<u32>) -> ExecutionFrame {
    ExecutionFrame {
        frame_index,
        parent_index: if trace_address.is_empty() {
            None
        } else {
            Some(0)
        },
        child_ordinal: *trace_address.last().unwrap_or(&0),
        depth: trace_address.len() as u16,
        trace_address,
        call_type: if frame_index == 0 {
            CallType::TopLevel
        } else {
            CallType::Call
        },
        from: addr(1),
        to: Some(addr(2)),
        value: U256::ZERO,
        sighash: None,
        gas_used: 0,
        error: None,
    }
}

pub fn transfer(
    idx: usize,
    frame_index: usize,
    from: Address,
    to: Address,
    asset: AssetId,
    storage_owner: Address,
) -> (Transfer, EnrichedTransfer) {
    let canonical = Transfer {
        transfer_id: idx as u64,
        from,
        to,
        asset,
        amount: U256::from(1u64 + idx as u64),
        execution_index: idx as u32,
        call_depth: frame_index as u16,
        log_index: None,
        trace_raw_index: None,
        frame_index: Some(frame_index),
        movement_source: MovementSource::Log,
        host_trace_depth: frame_index as u32,
        execution_caller: from,
        origin_trace: vec![0],
        origin_uncertain: false,
    };
    let enriched = EnrichedTransfer {
        transfer_ref: TransferRef(idx),
        frame_index,
        call_type: CallType::Call,
        caller: from,
        storage_owner,
        sighash: None,
        event_signature: None,
        hints: ProtocolHints::default(),
    };
    (canonical, enriched)
}

pub fn attribution(frames: Vec<ExecutionFrame>) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash: B256::ZERO,
        provider_id: ProviderId::Custom("test".to_string()),
        frames,
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

pub fn call_trace<'a>(
    canonical: &'a [Transfer],
    enriched: &'a [EnrichedTransfer],
    attr: &'a AttributedTransaction,
) -> CallTrace<'a> {
    CallTrace::from_layers(canonical, enriched, attr).expect("valid call trace fixture")
}
