//! Shared helpers for integration tests: fixtures, ERC20 log and trace builders.
//! Each test binary uses a subset of these; allow dead_code to avoid per-binary warnings.

#![allow(dead_code)]

pub mod generators;

use alloy_primitives::{Address, B256, U256};

use paralens::engine::{RawLog, RawTrace, RawTransaction};

pub const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

pub fn tx_hash(seed: u8) -> B256 {
    let mut b = [0u8; 32];
    b[0] = seed;
    b[31] = seed;
    B256::from(b)
}

pub fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

fn topic_from_addr(a: Address) -> [u8; 32] {
    let mut t = [0u8; 32];
    t[12..32].copy_from_slice(a.as_slice());
    t
}

fn amount_be_bytes(u: u128) -> Vec<u8> {
    U256::from(u).to_be_bytes::<32>().to_vec()
}

pub fn raw_tx(
    hash: B256,
    from: Address,
    to: Option<Address>,
    value: u128,
    logs: Vec<RawLog>,
    traces: Vec<RawTrace>,
) -> RawTransaction {
    RawTransaction {
        hash,
        block_number: 1,
        tx_index: 0,
        from,
        to,
        value: U256::from(value),
        gas_used: U256::ZERO,
        effective_gas_price: U256::ZERO,
        base_fee: None,
        miner: None,
        status: 1,
        logs,
        traces,
    }
}

pub fn erc20_log(
    token: Address,
    from: Address,
    to: Address,
    amount: u128,
    log_index: u32,
) -> RawLog {
    RawLog {
        address: token,
        topics: vec![
            ERC20_TRANSFER_TOPIC0,
            topic_from_addr(from),
            topic_from_addr(to),
        ],
        data: amount_be_bytes(amount),
        log_index,
    }
}

/// ERC20 log with amount as U256 (for extreme values that don't fit in u128).
pub fn erc20_log_u256(
    token: Address,
    from: Address,
    to: Address,
    amount: U256,
    log_index: u32,
) -> RawLog {
    RawLog {
        address: token,
        topics: vec![
            ERC20_TRANSFER_TOPIC0,
            topic_from_addr(from),
            topic_from_addr(to),
        ],
        data: amount.to_be_bytes::<32>().to_vec(),
        log_index,
    }
}

/// No-op log: zero-value transfer (engine will ignore it). Used to test that insertion of noise does not change flow_hash.
pub fn erc20_log_zero(token: Address, from: Address, to: Address, log_index: u32) -> RawLog {
    erc20_log(token, from, to, 0, log_index)
}

pub fn trace_call(from: Address, to: Address, value: u128, trace_address: Vec<u32>) -> RawTrace {
    RawTrace {
        from,
        to: Some(to),
        value: U256::from(value),
        trace_address,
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

/// Complex fixture: mixed ERC20 and native traces, multiple addresses and tokens.
/// All traces use non-empty trace_address so they are not skipped by the engine.
pub fn complex_realistic_tx_fixture() -> RawTransaction {
    let token_a = addr(0xaa);
    let token_b = addr(0xbb);
    let a = addr(1);
    let b = addr(2);
    let c = addr(3);
    let p = addr(10);

    let logs = vec![
        erc20_log(token_a, a, b, 100, 0),
        erc20_log(token_a, b, c, 50, 1),
        erc20_log(token_b, a, p, 200, 2),
    ];
    let traces = vec![
        trace_call(a, p, 100, vec![0]),
        trace_call(p, b, 100, vec![0, 0]),
        trace_call(a, c, 50, vec![1]),
    ];

    raw_tx(tx_hash(42), a, Some(p), 0, logs, traces)
}
