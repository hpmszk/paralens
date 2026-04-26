use alloy_primitives::{Address, B256, U256};
use paralens::classify::{classify_truth_requirement, TruthRequirement};
use paralens::engine::{RawLog, RawTrace, RawTransaction};

fn addr(byte: u8) -> Address {
    Address::from([byte; 20])
}

fn raw() -> RawTransaction {
    RawTransaction {
        hash: B256::from([1u8; 32]),
        block_number: 1,
        tx_index: 0,
        from: addr(1),
        to: Some(addr(2)),
        value: U256::ZERO,
        gas_used: U256::ZERO,
        effective_gas_price: U256::ZERO,
        base_fee: None,
        miner: None,
        status: 1,
        logs: vec![],
        traces: vec![],
    }
}

fn trace(to: Address, path: Vec<u32>) -> RawTrace {
    RawTrace {
        from: addr(1),
        to: Some(to),
        value: U256::ZERO,
        trace_address: path,
        error: None,
        trace_type: Some("call".to_string()),
        call_type: Some("call".to_string()),
        created_address: None,
        author: None,
        reward_type: None,
        refund_address: None,
        balance: None,
    }
}

fn log(address: Address) -> RawLog {
    RawLog {
        address,
        topics: vec![],
        data: vec![],
        log_index: 0,
    }
}

#[test]
fn simple_tx_is_heuristic() {
    let mut raw = raw();
    raw.traces.push(trace(addr(2), vec![0]));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Heuristic);
}

#[test]
fn delegatecall_requires_truth() {
    let mut raw = raw();
    let mut t = trace(addr(2), vec![0]);
    t.call_type = Some("delegatecall".to_string());
    raw.traces.push(t);
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn duplicate_callee_with_logs_requires_truth() {
    let mut raw = raw();
    raw.traces.push(trace(addr(9), vec![0]));
    raw.traces.push(trace(addr(9), vec![1]));
    raw.logs.push(log(addr(9)));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn errored_trace_with_logs_requires_truth() {
    let mut raw = raw();
    let mut t = trace(addr(2), vec![0]);
    t.error = Some("revert".to_string());
    raw.traces.push(t);
    raw.logs.push(log(addr(2)));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn create_with_created_address_log_requires_truth() {
    let mut raw = raw();
    let mut t = trace(addr(2), vec![0]);
    t.trace_type = Some("create".to_string());
    t.created_address = Some(addr(8));
    raw.traces.push(t);
    raw.logs.push(log(addr(8)));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn deep_tree_requires_truth() {
    let mut raw = raw();
    raw.traces.push(trace(addr(2), vec![0, 0, 0, 0, 0, 0]));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn large_trace_tree_requires_truth() {
    let mut raw = raw();
    for i in 0..11 {
        raw.traces.push(trace(addr(i as u8 + 2), vec![i]));
    }
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}

#[test]
fn unmatched_log_address_requires_truth() {
    let mut raw = raw();
    raw.traces.push(trace(addr(2), vec![0]));
    raw.logs.push(log(addr(3)));
    assert_eq!(classify_truth_requirement(&raw), TruthRequirement::Truth);
}
