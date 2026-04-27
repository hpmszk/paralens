//! Execution-ordered movement reconstruction.
//!
//! ## Ordering guarantees
//!
//! Every `Movement` receives an `execution_index` matching EVM execution order
//! to the maximum precision available from `eth_trace` + receipt data (no vmTrace).
//!
//! ### Log movements
//! Sorted by global `log_index` — EVM receipt order, authoritative.
//!
//! ### Trace-sourced ETH movements
//! ETH is credited to the callee at **frame entry**, before any callee code runs.
//! Correct sort position = just before the first log anywhere inside that call's
//! execution subtree.
//!
//! ### Sort keys (explicit total order — no `2m−1` on unsigned line)
//!
//! Events are ordered by `(anchor_log_index, phase, tie_break)`:
//!
//! | Kind | anchor | phase | tie_break |
//! |------|--------|-------|-----------|
//! | Top-level tx value | — | (prepended; always `execution_index` 0) | — |
//! | Trace: first subtree log at `m` | `m` | `0` | `trace_raw_index` |
//! | Log | `log_index` | `1` | `0` |
//! | Trace: no subtree logs; after left siblings through `M` | `M` | `2` | `trace_raw_index` |
//!
//! At the same `anchor`, phase order is `0 < 1 < 2`, so trace-at-entry always sorts
//! before the log at `m` (including **`m == 0`**, which the old `2m−1` encoding could not represent).
//!
//! **Caller-contract logs:** When a value trace is `from=C, to=…` but a related ERC-20 log has
//! `log.address=C` (unwrap / burn on `C`), host assignment may not attach that log to the trace
//! row (callee ≠ `C`). We still take `min(log_index | log.address == trace.from)` as a lower bound
//! so the native leg sorts before those logs.
//!
//! ## Log host assignment (two-pass structural)
//!
//! **Pass 1 — shallowest callee match.**  Each log is assigned to the shallowest trace
//! whose callee equals `log.address`.  This seeds per-trace `subtree_min/max` windows
//! with a conservative, never-too-deep initial assignment.
//!
//! **Pass 2 — windowed refinement.**  Each log is re-assigned to the *deepest* callee-
//! matching trace whose `[subtree_min, subtree_max]` window (built from pass-1 data)
//! contains `log.log_index`.  A deeper match inside a valid window is more specific.
//!
//! When two calls to the same contract emit logs with no intermediate distinguishing logs
//! between them, the passes cannot separate them — both remain on the shallowest frame.
//! This is an inherent limitation of `eth_trace`-only data; vmTrace is required to resolve it.
//!
//! This approach eliminates **depth bias** (deepest-first collapse) which merges same-token
//! calls on different branches into one host and breaks subtree windows.
//!
//! **WETH wrap / unwrap:** Standard WETH9 emits only `Deposit` / `Withdrawal` (two topics each),
//! not `Transfer`. Those logs are normalized to ERC-20 mint/burn legs (`0 → dst`, `src → 0`).
//!
//! ## Known hard limits (require vmTrace to fix)
//! - Delegatecall / proxy: `log.address` is the implementation; host assignment misses
//!   the proxy frame. Affected logs become unanchored; they still sort correctly by
//!   `log_index`, but `call_depth` metadata will read `0`.
//! - Reentrancy: DFS order diverges from real execution order for reentrant frames.
//! - Same-contract multi-call with no intermediate logs: both logs map to the shallowest
//!   matching frame; their relative assignment is indeterminate.

use alloy_primitives::{Address, U256};

use crate::reconstruction::attribution::{AttributedTransaction, ExecutionFrame};
use crate::reconstruction::boundary::{RawLog, RawTrace, RawTransaction};
use crate::reconstruction::movements::hash::{self, MOVEMENT_ID_ABSENT};

use super::{
    encode_asset_wire, AssetId, Movement, MovementOrigin, MovementSource,
    ERC1155_TRANSFER_SINGLE_TOPIC0, ERC20_TOPIC0, TX_STATUS_SUCCESS, WETH_DEPOSIT_TOPIC0,
    WETH_WITHDRAWAL_TOPIC0,
};

// ── types ─────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct PendingMovement {
    from: Address,
    to: Address,
    asset: AssetId,
    amount: U256,
    call_depth: u16,
    origin: MovementOrigin,
    log_index: Option<u32>,
    trace_raw_index: Option<u32>,
    trace_path_for_id: Vec<u32>,
    host_trace_index: Option<usize>,
    attributed_frame_index: Option<usize>,
}

fn trace_path_wire(path: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(path.len() * 4);
    for n in path {
        v.extend_from_slice(&n.to_be_bytes());
    }
    v
}

use super::log_host::{subtree_bounds_and_log_hosts, trace_sort_triple, SortTriple, PHASE_LOG};

// ── movement constructors ─────────────────────────────────────────────────────

fn try_trace_movement(trace: &RawTrace, raw_index: usize) -> Option<PendingMovement> {
    if trace.trace_type.as_deref() == Some("reward") {
        if trace.error.is_some() {
            return None;
        }
        let author = trace.author.filter(|a| !a.is_zero())?;
        let amt = if trace.value > U256::ZERO {
            trace.value
        } else if let Some(b) = trace.balance.filter(|b| *b > U256::ZERO) {
            b
        } else {
            return None;
        };
        let from = if trace.from.is_zero() {
            Address::ZERO
        } else {
            trace.from
        };
        let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
        return Some(PendingMovement {
            from,
            to: author,
            asset: AssetId::NativeEth,
            amount: amt,
            call_depth: depth,
            origin: MovementOrigin::BlockReward,
            log_index: None,
            trace_raw_index: Some(raw_index as u32),
            trace_path_for_id: trace.trace_address.clone(),
            host_trace_index: Some(raw_index),
            attributed_frame_index: None,
        });
    }

    let is_root_create =
        trace.trace_address.is_empty() && trace.trace_type.as_deref() == Some("create");
    if trace.trace_address.is_empty() && !is_root_create {
        return None;
    }
    if trace.value == U256::ZERO || trace.error.is_some() {
        return None;
    }
    if matches!(
        trace.call_type.as_deref(),
        Some("delegatecall") | Some("staticcall")
    ) {
        return None;
    }
    let ok = trace.trace_type.as_deref().map_or(true, |t| {
        matches!(t, "call" | "selfdestruct" | "suicide" | "create")
    });
    if !ok {
        return None;
    }
    let to = trace
        .to
        .or(trace.created_address)
        .filter(|a| !a.is_zero())?;
    if trace.from.is_zero() && trace.trace_type.as_deref() != Some("create") {
        return None;
    }
    let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
    Some(PendingMovement {
        from: trace.from,
        to,
        asset: AssetId::NativeEth,
        amount: trace.value,
        call_depth: depth,
        origin: MovementOrigin::TraceCall,
        log_index: None,
        trace_raw_index: Some(raw_index as u32),
        trace_path_for_id: trace.trace_address.clone(),
        host_trace_index: Some(raw_index),
        attributed_frame_index: None,
    })
}

fn try_log_movement(
    log: &RawLog,
    traces: &[RawTrace],
    refined_host: Option<usize>,
    attributed_frame: Option<&ExecutionFrame>,
) -> Option<PendingMovement> {
    if log.topics.is_empty() {
        return None;
    }
    let call_depth = attributed_frame
        .map(|frame| frame.depth.saturating_sub(1))
        .or_else(|| {
            refined_host
                .and_then(|i| traces.get(i))
                .map(|t| t.trace_address.len().min(u16::MAX as usize) as u16)
        })
        .unwrap_or(0);

    if log.topics[0] == WETH_DEPOSIT_TOPIC0 && log.topics.len() == 2 && log.data.len() >= 32 {
        let to = Address::from_slice(&log.topics[1][12..32]);
        let amount = U256::from_be_slice(&log.data[0..32]);
        if amount == U256::ZERO || to.is_zero() {
            return None;
        }
        return Some(PendingMovement {
            from: Address::ZERO,
            to,
            asset: AssetId::Erc20(log.address),
            amount,
            call_depth,
            origin: MovementOrigin::Erc20TransferLog,
            log_index: Some(log.log_index),
            trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
            attributed_frame_index: attributed_frame.map(|frame| frame.frame_index),
        });
    }

    if log.topics[0] == WETH_WITHDRAWAL_TOPIC0 && log.topics.len() == 2 && log.data.len() >= 32 {
        let from = Address::from_slice(&log.topics[1][12..32]);
        let amount = U256::from_be_slice(&log.data[0..32]);
        if amount == U256::ZERO || from.is_zero() {
            return None;
        }
        return Some(PendingMovement {
            from,
            to: Address::ZERO,
            asset: AssetId::Erc20(log.address),
            amount,
            call_depth,
            origin: MovementOrigin::Erc20TransferLog,
            log_index: Some(log.log_index),
            trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
            attributed_frame_index: attributed_frame.map(|frame| frame.frame_index),
        });
    }

    if log.topics.len() < 3 {
        return None;
    }

    if log.topics[0] == ERC1155_TRANSFER_SINGLE_TOPIC0
        && log.topics.len() >= 4
        && log.data.len() >= 64
    {
        let from = Address::from_slice(&log.topics[2][12..32]);
        let to = Address::from_slice(&log.topics[3][12..32]);
        let token_id = U256::from_be_slice(&log.data[0..32]);
        let amount = U256::from_be_slice(&log.data[32..64]);
        if amount == U256::ZERO {
            return None;
        }
        return Some(PendingMovement {
            from,
            to,
            asset: AssetId::Erc1155(log.address, token_id),
            amount,
            call_depth,
            origin: MovementOrigin::Erc1155TransferLog,
            log_index: Some(log.log_index),
            trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
            attributed_frame_index: attributed_frame.map(|frame| frame.frame_index),
        });
    }

    if log.topics[0] != ERC20_TOPIC0 {
        return None;
    }
    let from = Address::from_slice(&log.topics[1][12..32]);
    let to = Address::from_slice(&log.topics[2][12..32]);
    if from.is_zero() && to.is_zero() {
        return None;
    }

    if log.topics.len() >= 4 {
        let token_id = U256::from_be_slice(&log.topics[3]);
        return Some(PendingMovement {
            from,
            to,
            asset: AssetId::Nft(log.address, token_id),
            amount: U256::from(1u8),
            call_depth,
            origin: MovementOrigin::Erc721TransferLog,
            log_index: Some(log.log_index),
            trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
            attributed_frame_index: attributed_frame.map(|frame| frame.frame_index),
        });
    }

    let amount = if log.data.len() >= 32 {
        U256::from_be_slice(&log.data[0..32])
    } else {
        U256::ZERO
    };
    if amount == U256::ZERO {
        return None;
    }

    Some(PendingMovement {
        from,
        to,
        asset: AssetId::Erc20(log.address),
        amount,
        call_depth,
        origin: MovementOrigin::Erc20TransferLog,
        log_index: Some(log.log_index),
        trace_raw_index: None,
        trace_path_for_id: Vec::new(),
        host_trace_index: refined_host,
        attributed_frame_index: attributed_frame.map(|frame| frame.frame_index),
    })
}

// ── public entry point ────────────────────────────────────────────────────────

fn frame_to_trace_map(
    attribution: &AttributedTransaction,
    traces: &[RawTrace],
) -> Vec<Option<usize>> {
    let mut out = vec![None; attribution.frames.len()];
    let mut cursor = 0usize;
    for frame in &attribution.frames {
        let wanted_depth = frame.depth.saturating_sub(1) as usize;
        while cursor < traces.len() {
            let trace = &traces[cursor];
            let trace_to = trace.to.or(trace.created_address);
            let matches = trace.from == frame.from
                && trace_to == frame.to
                && trace.trace_address.len() == wanted_depth;
            let idx = cursor;
            cursor += 1;
            if matches {
                out[frame.frame_index] = Some(idx);
                break;
            }
        }
    }
    out
}

pub fn rebuild_movements(
    raw: &RawTransaction,
    attribution: Option<&AttributedTransaction>,
    require_success: bool,
) -> Vec<Movement> {
    if require_success && raw.status != TX_STATUS_SUCCESS {
        return Vec::new();
    }
    let tx_hash_bytes: [u8; 32] = raw.hash.0;
    let traces = &raw.traces;

    let (sub_min, sub_max, heuristic_log_hosts) = subtree_bounds_and_log_hosts(&raw.logs, traces);
    let frame_to_trace = attribution.map(|attr| frame_to_trace_map(attr, traces));
    let log_hosts: Vec<Option<usize>> = match (attribution, frame_to_trace.as_ref()) {
        (Some(attr), Some(map)) => raw
            .logs
            .iter()
            .enumerate()
            .map(|(i, _)| {
                attr.attributed_logs
                    .get(i)
                    .and_then(|log| map.get(log.frame_index).copied().flatten())
            })
            .collect(),
        _ => heuristic_log_hosts,
    };
    let global_max_log = raw.logs.iter().map(|l| l.log_index).max();

    let mut tx_value: Option<PendingMovement> = None;
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                tx_value = Some(PendingMovement {
                    from: raw.from,
                    to,
                    asset: AssetId::NativeEth,
                    amount: raw.value,
                    call_depth: 0,
                    origin: MovementOrigin::TxValue,
                    log_index: None,
                    trace_raw_index: None,
                    trace_path_for_id: Vec::new(),
                    host_trace_index: None,
                    attributed_frame_index: attribution
                        .and_then(|attr| attr.frames.first())
                        .map(|frame| frame.frame_index),
                });
            }
        }
    }

    let mut pending: Vec<(SortTriple, PendingMovement)> = Vec::new();

    for (i, (log, refined_host)) in raw.logs.iter().zip(log_hosts.iter()).enumerate() {
        let attributed_frame = attribution
            .and_then(|attr| attr.attributed_logs.get(i))
            .and_then(|log| attribution.and_then(|attr| attr.frames.get(log.frame_index)));
        if let Some(pm) = try_log_movement(log, traces, *refined_host, attributed_frame) {
            let li = pm.log_index.unwrap_or(0);
            let key = (li, PHASE_LOG, 0);
            pending.push((key, pm));
        }
    }

    for (i, trace) in traces.iter().enumerate() {
        if let Some(mut pm) = try_trace_movement(trace, i) {
            pm.attributed_frame_index = frame_to_trace
                .as_ref()
                .and_then(|map| map.iter().position(|trace_index| *trace_index == Some(i)));
            let key = trace_sort_triple(i, traces, &raw.logs, &sub_min, &sub_max, global_max_log);
            pending.push((key, pm));
        }
    }

    pending.sort_by(|(a, _), (b, _)| a.cmp(b));

    fn finish_movement(
        tx_hash_bytes: &[u8; 32],
        execution_index: u32,
        pm: PendingMovement,
        traces: &[RawTrace],
        attribution: Option<&AttributedTransaction>,
    ) -> Movement {
        let wire = encode_asset_wire(&pm.asset);
        let log_ix = pm.log_index.unwrap_or(MOVEMENT_ID_ABSENT);
        let path_wire = trace_path_wire(&pm.trace_path_for_id);
        let movement_id = hash::movement_id(
            tx_hash_bytes,
            pm.origin.to_u8(),
            log_ix,
            &path_wire,
            pm.from,
            pm.to,
            &wire,
            pm.amount,
        );
        let execution_caller = pm
            .attributed_frame_index
            .and_then(|i| attribution.and_then(|attr| attr.frames.get(i)))
            .map(|frame| frame.from)
            .unwrap_or_else(|| match pm.host_trace_index {
                Some(i) => traces.get(i).map(|t| t.from).unwrap_or(Address::ZERO),
                None => match pm.origin {
                    MovementOrigin::TxValue => pm.from,
                    MovementOrigin::Erc20TransferLog
                    | MovementOrigin::Erc721TransferLog
                    | MovementOrigin::Erc1155TransferLog => Address::ZERO,
                    MovementOrigin::TraceCall | MovementOrigin::BlockReward => pm.from,
                },
            });
        let (origin_trace, origin_uncertain) = match pm.host_trace_index {
            Some(i) => traces
                .get(i)
                .map(|t| {
                    let is_delegatecall = matches!(t.call_type.as_deref(), Some("delegatecall"));
                    let log_sourced = matches!(
                        pm.origin,
                        MovementOrigin::Erc20TransferLog
                            | MovementOrigin::Erc721TransferLog
                            | MovementOrigin::Erc1155TransferLog
                    );
                    // Delegatecall frames have mismatched log.address vs callee —
                    // the assignment is structurally incorrect.
                    let uncertain = if pm.attributed_frame_index.is_some() {
                        false
                    } else {
                        is_delegatecall || log_sourced
                    };
                    (t.trace_address.clone(), uncertain)
                })
                .unwrap_or_else(|| {
                    let uncertain = matches!(
                        pm.origin,
                        MovementOrigin::Erc20TransferLog
                            | MovementOrigin::Erc721TransferLog
                            | MovementOrigin::Erc1155TransferLog
                    );
                    (Vec::new(), pm.attributed_frame_index.is_none() && uncertain)
                }),
            None => {
                let uncertain = matches!(
                    pm.origin,
                    MovementOrigin::Erc20TransferLog
                        | MovementOrigin::Erc721TransferLog
                        | MovementOrigin::Erc1155TransferLog
                );
                (Vec::new(), pm.attributed_frame_index.is_none() && uncertain)
            }
        };

        Movement {
            movement_id,
            from: pm.from,
            to: pm.to,
            asset: pm.asset,
            amount: pm.amount,
            execution_index,
            execution_caller,
            call_depth: pm.call_depth,
            origin: pm.origin,
            log_index: pm.log_index,
            trace_raw_index: pm.trace_raw_index,
            frame_index: pm.attributed_frame_index,
            movement_source: MovementSource::from(pm.origin),
            host_trace_depth: pm.call_depth as u32,
            origin_trace,
            origin_uncertain,
        }
    }

    let cap = tx_value.is_some() as usize + pending.len();
    let mut movements: Vec<Movement> = Vec::with_capacity(cap);
    let mut next_ex: u32 = 0;
    if let Some(pm) = tx_value {
        movements.push(finish_movement(
            &tx_hash_bytes,
            next_ex,
            pm,
            traces,
            attribution,
        ));
        next_ex += 1;
    }
    for (_, pm) in pending {
        movements.push(finish_movement(
            &tx_hash_bytes,
            next_ex,
            pm,
            traces,
            attribution,
        ));
        next_ex += 1;
    }

    movements
}

#[cfg(test)]
mod weth_wrap_unwrap_log_tests {
    use super::*;
    use crate::reconstruction::boundary::RawTransaction;
    use crate::reconstruction::movements::{AssetId, MovementOrigin};
    use alloy_primitives::{address, b256, Address, U256};

    fn raw_tx(logs: Vec<RawLog>, traces: Vec<RawTrace>) -> RawTransaction {
        RawTransaction {
            hash: b256!("0101010101010101010101010101010101010101010101010101010101010101"),
            block_number: 1,
            tx_index: 0,
            from: address!("dead000000000000000000000000000000000001"),
            to: Some(address!("dead000000000000000000000000000000000002")),
            value: U256::ZERO,
            gas_used: U256::from(21_000u64),
            effective_gas_price: U256::from(1u64),
            base_fee: None,
            miner: None,
            status: TX_STATUS_SUCCESS,
            logs,
            traces,
        }
    }

    fn topic_addr(a: Address) -> [u8; 32] {
        let mut t = [0u8; 32];
        t[12..32].copy_from_slice(a.as_slice());
        t
    }

    #[test]
    fn weth_deposit_emits_mint_style_erc20_movement() {
        let weth = address!("c02aaa39b223fe8d0a0e5c4f27ead9083c756cc2");
        let user = address!("1111111111111111111111111111111111111111");
        let logs = vec![RawLog {
            address: weth,
            topics: vec![WETH_DEPOSIT_TOPIC0, topic_addr(user)],
            data: U256::from(1000u64).to_be_bytes::<32>().to_vec(),
            log_index: 3,
        }];
        let raw = raw_tx(logs, vec![]);
        let ms = rebuild_movements(&raw, None, true);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].from, Address::ZERO);
        assert_eq!(ms[0].to, user);
        assert_eq!(ms[0].asset, AssetId::Erc20(weth));
        assert_eq!(ms[0].amount, U256::from(1000u64));
        assert_eq!(ms[0].origin, MovementOrigin::Erc20TransferLog);
        assert_eq!(ms[0].log_index, Some(3));
    }

    #[test]
    fn weth_withdrawal_emits_burn_style_erc20_movement() {
        let weth = address!("c02aaa39b223fe8d0a0e5c4f27ead9083c756cc2");
        let user = address!("2222222222222222222222222222222222222222");
        let logs = vec![RawLog {
            address: weth,
            topics: vec![WETH_WITHDRAWAL_TOPIC0, topic_addr(user)],
            data: U256::from(500u64).to_be_bytes::<32>().to_vec(),
            log_index: 7,
        }];
        let raw = raw_tx(logs, vec![]);
        let ms = rebuild_movements(&raw, None, true);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].from, user);
        assert_eq!(ms[0].to, Address::ZERO);
        assert_eq!(ms[0].asset, AssetId::Erc20(weth));
        assert_eq!(ms[0].amount, U256::from(500u64));
        assert_eq!(ms[0].origin, MovementOrigin::Erc20TransferLog);
    }
}
