//! Align [`AttributedLog`](../types/AttributedLog) rows to Hypersync [`RawLog`](crate::reconstruction::RawLog) when
//! Geth `callTracer` mis-reports the `index` field (or omits it and every log decodes as `0x0`).

use alloy_primitives::Address;
use crate::reconstruction::RawLog;

use super::error::AttributionError;
use super::types::{AttributedLog, AttributedTransaction};

fn fingerprint_raw(r: &RawLog) -> (Address, Vec<u8>, Vec<u8>) {
    let mut topics = Vec::with_capacity(32 * r.topics.len());
    for t in &r.topics {
        topics.extend_from_slice(t);
    }
    (r.address, topics, r.data.clone())
}

fn fingerprint_att(a: &AttributedLog) -> (Address, Vec<u8>, Vec<u8>) {
    let mut topics = Vec::with_capacity(32 * a.topics.len());
    for t in &a.topics {
        topics.extend_from_slice(t.as_slice());
    }
    (a.address, topics, a.data.clone())
}

/// Pairs each receipt log to one attributed log with the same (address, topics, data) in receipt
/// order, and rewrites `log_index` from the receipt. `attribution.attributed_logs` is replaced
/// in **receipt order** (same as the slice, which must be sorted by `log_index`).
pub fn reconcile_attributed_logs_to_receipt(
    attribution: &mut AttributedTransaction,
    receipt: &[RawLog],
) -> Result<(), AttributionError> {
    if attribution.attributed_logs.len() != receipt.len() {
        return Err(AttributionError::LogCountMismatch {
            attributed: attribution.attributed_logs.len(),
            receipt: receipt.len(),
        });
    }
    if receipt.is_empty() {
        return Ok(());
    }

    let n = attribution.attributed_logs.len();
    let mut used = vec![false; n];
    let mut rebuilt = Vec::with_capacity(n);

    for (ri, r) in receipt.iter().enumerate() {
        let want = fingerprint_raw(r);
        let mut done = false;
        for (j, al) in attribution.attributed_logs.iter().enumerate() {
            if used[j] {
                continue;
            }
            if fingerprint_att(al) == want {
                let mut al = al.clone();
                al.log_index = r.log_index;
                used[j] = true;
                rebuilt.push(al);
                done = true;
                break;
            }
        }
        if !done {
            return Err(AttributionError::LogMismatch { at: ri });
        }
    }

    if used.iter().any(|u| !*u) {
        return Err(AttributionError::LogCountMismatch {
            attributed: n,
            receipt: receipt.len(),
        });
    }

    attribution.attributed_logs = rebuilt;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reconstruction::attribution::types::{AttributedTransaction, DataQuality};
    use crate::reconstruction::trace_rpc::ProviderId;
    use alloy_primitives::{address, b256, B256};

    #[test]
    fn rewrites_shuffled_log_indices() {
        let t0 = b256!("0000000000000000000000000000000000000000000000000000000000000001");
        let t1 = b256!("0000000000000000000000000000000000000000000000000000000000000002");
        let a = address!("0x00000000000000000000000000000000000000aa");
        let receipt = vec![
            RawLog {
                address: a,
                topics: vec![t0.0],
                data: vec![0xde, 0xad],
                log_index: 0,
            },
            RawLog {
                address: a,
                topics: vec![t1.0],
                data: vec![0xbe, 0xaf],
                log_index: 1,
            },
        ];
        // Same events as receipt but with wrong / swapped log_index (as if callTracer set index 0 on all)
        let mut att = AttributedTransaction {
            tx_hash: B256::ZERO,
            provider_id: ProviderId::Custom("t".to_string()),
            frames: vec![],
            attributed_logs: vec![
                AttributedLog {
                    log_index: 0,
                    frame_index: 0,
                    address: a,
                    topics: vec![t0],
                    data: vec![0xde, 0xad],
                },
                AttributedLog {
                    log_index: 0,
                    frame_index: 1,
                    address: a,
                    topics: vec![t1],
                    data: vec![0xbe, 0xaf],
                },
            ],
            attributed_transfers: vec![],
            data_quality: DataQuality::Canonical,
        };
        reconcile_attributed_logs_to_receipt(&mut att, &receipt).expect("reconcile");
        assert_eq!(att.attributed_logs[0].log_index, 0);
        assert_eq!(att.attributed_logs[1].log_index, 1);
        assert_eq!(att.attributed_logs[0].topics[0], t0);
    }
}
