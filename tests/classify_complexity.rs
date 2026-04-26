use alloy_primitives::{address, b256, Address, U256};
use paralens::reconstruction::route::{classify_truth_requirement, TruthRequirement};
use paralens::reconstruction::{RawLog, RawTrace, RawTransaction};

fn raw(traces: Vec<RawTrace>, logs: Vec<RawLog>) -> RawTransaction {
    RawTransaction {
        hash: b256!("0000000000000000000000000000000000000000000000000000000000000001"),
        block_number: 1,
        tx_index: 0,
        from: address!("1000000000000000000000000000000000000000"),
        to: Some(address!("2000000000000000000000000000000000000000")),
        value: U256::ZERO,
        gas_used: U256::from(21_000),
        effective_gas_price: U256::from(1),
        base_fee: None,
        miner: None,
        status: 1,
        logs,
        traces,
    }
}

fn trace(to: Address, call_type: &str) -> RawTrace {
    RawTrace {
        from: address!("1000000000000000000000000000000000000000"),
        to: Some(to),
        value: U256::ZERO,
        trace_address: vec![0],
        error: None,
        trace_type: Some("call".to_string()),
        call_type: Some(call_type.to_string()),
        created_address: None,
        author: None,
        reward_type: None,
        refund_address: None,
        balance: None,
    }
}

fn log(address: Address) -> RawLog {
    RawLog { address, topics: Vec::new(), data: Vec::new(), log_index: 0 }
}

#[test]
fn simple_trace_is_hypersync_safe() {
    let token = address!("3000000000000000000000000000000000000000");
    assert_eq!(classify_truth_requirement(&raw(vec![trace(token, "call")], vec![log(token)])), TruthRequirement::Heuristic);
}

#[test]
fn delegatecall_forces_truth_path() {
    let implementation = address!("4000000000000000000000000000000000000000");
    assert_eq!(classify_truth_requirement(&raw(vec![trace(implementation, "delegatecall")], vec![])), TruthRequirement::Truth);
}

#[test]
fn unmatched_log_address_forces_truth_path() {
    let token = address!("3000000000000000000000000000000000000000");
    let other = address!("5000000000000000000000000000000000000000");
    assert_eq!(classify_truth_requirement(&raw(vec![trace(token, "call")], vec![log(other)])), TruthRequirement::Truth);
}
