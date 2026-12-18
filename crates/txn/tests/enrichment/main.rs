use alloy_primitives::{b256, Address, B256, U256};
use paralens_txn::enrichment::{enrich, BytecodeIndex, EnrichedTransfer, ProtocolKind};
use paralens_txn::reconstruction::attribution::{
    AttributedLog, AttributedTransaction, CallType, DataQuality, ExecutionFrame,
};
use paralens_txn::reconstruction::trace_rpc::ProviderId;
use paralens_txn::reconstruction::{AssetId, Movement, MovementOrigin, MovementSource};

mod aa;
mod bijection;
mod bytecode_collision;
mod confidence;
mod determinism;
mod diamond;
mod erc777;
mod fee_on_transfer;
mod selfdestruct;
mod unknown;

fn addr(byte: u8) -> Address {
    let mut raw = [0u8; 20];
    raw[19] = byte;
    Address::from(raw)
}

fn frame(
    frame_index: usize,
    call_type: CallType,
    from: Address,
    to: Address,
    sighash: Option<[u8; 4]>,
) -> ExecutionFrame {
    ExecutionFrame {
        frame_index,
        parent_index: frame_index.checked_sub(1),
        trace_address: if frame_index == 0 {
            Vec::new()
        } else {
            vec![frame_index.saturating_sub(1).min(u32::MAX as usize) as u32]
        },
        child_ordinal: frame_index.saturating_sub(1).min(u32::MAX as usize) as u32,
        depth: frame_index.saturating_add(1).min(u16::MAX as usize) as u16,
        call_type,
        from,
        to: Some(to),
        value: U256::ZERO,
        sighash,
        gas_used: 0,
        error: None,
    }
}

fn transfer(idx: usize, frame_index: usize, log_index: Option<u32>) -> Movement {
    Movement {
        movement_id: idx as u64,
        from: addr(1),
        to: addr(2),
        asset: AssetId::Erc20(addr(9)),
        amount: U256::from(100 + idx as u64),
        execution_index: idx as u32,
        execution_caller: addr(1),
        call_depth: frame_index as u16,
        origin: MovementOrigin::TraceCall,
        log_index,
        trace_raw_index: None,
        frame_index: Some(frame_index),
        movement_source: if log_index.is_some() {
            MovementSource::Log
        } else {
            MovementSource::Trace
        },
        host_trace_depth: frame_index as u32,
        origin_trace: vec![frame_index as u32],
        origin_uncertain: false,
    }
}

fn attribution(frames: Vec<ExecutionFrame>, logs: Vec<AttributedLog>) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash: B256::ZERO,
        provider_id: ProviderId::Custom("test".to_string()),
        frames,
        attributed_logs: logs,
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

fn log(log_index: u32, frame_index: usize, address: Address, topic0: B256) -> AttributedLog {
    AttributedLog {
        log_index,
        frame_index,
        address,
        topics: vec![topic0],
        data: Vec::new(),
    }
}

fn enrich_ok(
    movements: &[Movement],
    attr: &AttributedTransaction,
    bytecode: Option<&dyn BytecodeIndex>,
) -> Vec<EnrichedTransfer> {
    enrich(movements, attr, bytecode).expect("enrichment should succeed")
}

const UNISWAP_V2_SWAP_TOPIC0: B256 =
    b256!("d78ad95fa46c994b6551d0da85fc275fe613ce37657fb8d5e3d130840159d822");
