//! High-cardinality stress test: 1000+ logs, 2000+ traces, 100+ tokens.
//! Validates no O(n²) explosions, no overflow, hash stability, and conservation at scale.

mod common;
use common::*;

use std::collections::HashMap;

use alloy_primitives::{Address, I256, U256};
use paralens::engine::AssetId;
use paralens::engine::{RawLog, RawTrace};
use paralens::{run, FlowState, RawTransaction};
use rand::Rng;
use rand::SeedableRng;

fn run_pipeline(raw: &RawTransaction) -> FlowState {
    let (_, _, _, _, flow) = run(raw.clone(), None);
    flow
}

fn assert_conservation(flow: &FlowState) {
    let mut native_sum = I256::ZERO;
    let mut by_token: HashMap<Address, I256> = HashMap::new();

    let mut by_nft: HashMap<(Address, alloy_primitives::U256), I256> = HashMap::new();
    let mut by_erc1155: HashMap<(Address, alloy_primitives::U256), I256> = HashMap::new();
    for ((_, asset), e) in &flow.per_address_asset {
        match asset {
            AssetId::NativeEth => native_sum += e.net,
            AssetId::Erc20(addr) => *by_token.entry(*addr).or_insert(I256::ZERO) += e.net,
            AssetId::Nft(collection, token_id) => {
                *by_nft.entry((*collection, *token_id)).or_insert(I256::ZERO) += e.net;
            }
            AssetId::Erc1155(collection, token_id) => {
                *by_erc1155
                    .entry((*collection, *token_id))
                    .or_insert(I256::ZERO) += e.net;
            }
        }
    }

    assert_eq!(native_sum, I256::ZERO, "Sum(NativeEth) must be 0");
    for (token, sum) in by_token {
        assert_eq!(
            sum,
            I256::ZERO,
            "Sum(ERC20) for token {:?} must be 0",
            token
        );
    }
    for ((collection, token_id), sum) in by_nft {
        assert_eq!(
            sum,
            I256::ZERO,
            "Sum(NFT) for {:?}#{} must be 0",
            collection,
            token_id
        );
    }
    for ((collection, token_id), sum) in by_erc1155 {
        assert_eq!(
            sum,
            I256::ZERO,
            "Sum(ERC1155) for {:?}#{} must be 0",
            collection,
            token_id
        );
    }
    assert!(
        flow.conservation_warnings.is_empty(),
        "No conservation warnings: {:?}",
        flow.conservation_warnings
    );
}

fn assert_deterministic(raw: &RawTransaction) {
    let f1 = run_pipeline(raw);
    let f2 = run_pipeline(raw);
    assert_eq!(
        f1.flow_hash, f2.flow_hash,
        "Repeated run must yield same flow_hash"
    );
}

#[test]
fn high_cardinality_1500_logs_2000_traces_200_tokens() {
    let mut rng = rand::rngs::StdRng::seed_from_u64(12345);

    const NUM_LOGS: usize = 1500;
    const NUM_TRACES: usize = 2000;
    const NUM_TOKENS: u8 = 200;
    const NUM_ADDRESSES: u8 = 150;

    let mut logs: Vec<RawLog> = Vec::with_capacity(NUM_LOGS);
    for i in 0..NUM_LOGS {
        let token = addr(rng.gen_range(0..NUM_TOKENS));
        let from = addr(rng.gen_range(0..NUM_ADDRESSES));
        let to = addr(rng.gen_range(0..NUM_ADDRESSES));
        let amount = rng.gen_range(1..1_000_000u64) as u128;
        logs.push(erc20_log(token, from, to, amount, i as u32));
    }

    let mut traces: Vec<RawTrace> = Vec::with_capacity(NUM_TRACES);
    for _ in 0..NUM_TRACES {
        let depth = rng.gen_range(1..=5);
        let trace_address: Vec<u32> = (0..depth).map(|_| rng.gen_range(0..20)).collect();
        let from = addr(rng.gen_range(0..NUM_ADDRESSES));
        let to = addr(rng.gen_range(0..NUM_ADDRESSES));
        let value = rng.gen_range(0..10_000u64) as u128;
        traces.push(trace_call(from, to, value, trace_address));
    }

    let raw = raw_tx(tx_hash(0), addr(0), Some(addr(1)), 0, logs, traces);

    let result = run_pipeline(&raw);
    assert_conservation(&result);
    assert_deterministic(&raw);
}

#[test]
fn high_cardinality_u256_near_max_no_overflow() {
    let mut rng = rand::rngs::StdRng::seed_from_u64(99999);

    const NUM_LOGS: usize = 100;
    const NUM_TRACES: usize = 100;
    const NUM_TOKENS: u8 = 20;
    const NUM_ADDRESSES: u8 = 30;

    let near_max_u128 = u128::MAX - 1000;

    let mut logs: Vec<RawLog> = Vec::with_capacity(NUM_LOGS);
    for i in 0..NUM_LOGS {
        let token = addr(rng.gen_range(0..NUM_TOKENS));
        let from = addr(rng.gen_range(0..NUM_ADDRESSES));
        let to = addr(rng.gen_range(0..NUM_ADDRESSES));
        let amount = if i % 10 == 0 {
            near_max_u128
        } else {
            rng.gen_range(1..1_000_000u64) as u128
        };
        logs.push(erc20_log(token, from, to, amount, i as u32));
    }

    let mut traces: Vec<RawTrace> = Vec::with_capacity(NUM_TRACES);
    for i in 0..NUM_TRACES {
        let depth = rng.gen_range(1..=4);
        let trace_address: Vec<u32> = (0..depth).map(|_| rng.gen_range(0..10)).collect();
        let from = addr(rng.gen_range(0..NUM_ADDRESSES));
        let to = addr(rng.gen_range(0..NUM_ADDRESSES));
        let value = if i % 5 == 0 {
            near_max_u128
        } else {
            rng.gen_range(0..1000u64) as u128
        };
        traces.push(trace_call(from, to, value, trace_address));
    }

    let raw = raw_tx(tx_hash(0), addr(0), Some(addr(1)), 0, logs, traces);

    let result = run_pipeline(&raw);
    assert_conservation(&result);
    assert_deterministic(&raw);
    assert!(
        result.conservation_warnings.is_empty(),
        "No overflow or netting errors: {:?}",
        result.conservation_warnings
    );
}

#[test]
fn extreme_u256_max_minus_small_offset() {
    let a = addr(1);
    let b = addr(2);
    let token = addr(0xaa);

    let offset = U256::from(1u64);
    let big = U256::MAX - offset;

    let logs = vec![
        erc20_log_u256(token, a, b, big, 0),
        erc20_log_u256(token, b, a, big, 1),
    ];
    let raw = raw_tx(tx_hash(1), a, Some(b), 0, logs, vec![]);

    let result = run_pipeline(&raw);
    assert_conservation(&result);
    assert_deterministic(&raw);
}
