use alloy_primitives::{Address, B256, U256};

use crate::reconstruction::trace_rpc::{NormalizedCallFrame, ProviderId};

use super::flatten::flatten_call_tree;
use super::types::{
    AttributedLog, AttributedTransaction, AttributedTransfer, CallType, DataQuality, TransferKind,
};

pub fn attribute_from_call_tree(root: &NormalizedCallFrame) -> AttributedTransaction {
    attribute_from_call_tree_with_context(
        B256::ZERO,
        ProviderId::Custom("unknown".to_string()),
        root,
    )
}

pub fn attribute_from_call_tree_with_context(
    tx_hash: B256,
    provider_id: ProviderId,
    root: &NormalizedCallFrame,
) -> AttributedTransaction {
    let frames = flatten_call_tree(root);
    // @todo should replace with error for production
    debug_assert!(frames
        .iter()
        .enumerate()
        .all(|(idx, frame)| frame.frame_index == idx));
    let mut attributed_logs = Vec::new();
    let mut attributed_transfers = Vec::new();
    let mut next_frame_index = 0usize;
    collect_frame_events(
        root,
        &mut next_frame_index,
        &mut attributed_logs,
        &mut attributed_transfers,
    );
    attributed_logs.sort_by_key(|log| log.log_index);
    AttributedTransaction {
        tx_hash,
        provider_id,
        frames,
        attributed_logs,
        attributed_transfers,
        data_quality: DataQuality::Canonical,
    }
}

fn collect_frame_events(
    frame: &NormalizedCallFrame,
    next_frame_index: &mut usize,
    logs: &mut Vec<AttributedLog>,
    transfers: &mut Vec<AttributedTransfer>,
) {
    let frame_index = *next_frame_index;
    *next_frame_index += 1;

    if is_call_value_transfer(frame) {
        if let Some(to) = frame.to {
            transfers.push(AttributedTransfer {
                frame_index,
                from: frame.from,
                to,
                value: frame.value,
                kind: TransferKind::CallValue,
            });
        }
    }

    let mut local_logs: Vec<_> = frame.logs.iter().collect();
    local_logs.sort_by_key(|log| (log.position, log.index));
    let mut emitted = vec![false; local_logs.len()];

    for position in 0..=frame.calls.len() {
        for (idx, log) in local_logs.iter().enumerate() {
            if !emitted[idx] && log.position == position as u32 {
                logs.push(AttributedLog {
                    log_index: log.index,
                    frame_index,
                    address: log.address,
                    topics: log.topics.clone(),
                    data: log.data.clone(),
                });
                emitted[idx] = true;
            }
        }
        if let Some(child) = frame.calls.get(position) {
            collect_frame_events(child, next_frame_index, logs, transfers);
        }
    }

    for (idx, log) in local_logs.iter().enumerate() {
        if !emitted[idx] {
            logs.push(AttributedLog {
                log_index: log.index,
                frame_index,
                address: log.address,
                topics: log.topics.clone(),
                data: log.data.clone(),
            });
        }
    }

    if frame.call_type == CallType::SelfDestruct && frame.value > U256::ZERO {
        if let Some(to) = frame.to {
            transfers.push(AttributedTransfer {
                frame_index,
                from: frame.from,
                to,
                value: frame.value,
                kind: TransferKind::SelfDestruct,
            });
        }
    }
}

fn is_call_value_transfer(frame: &NormalizedCallFrame) -> bool {
    frame.value > U256::ZERO
        && matches!(
            frame.call_type,
            CallType::Call | CallType::CallCode | CallType::TopLevel
        )
        && frame.from != Address::ZERO
}
