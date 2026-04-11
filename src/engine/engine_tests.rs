//! Comprehensive unit test suite for L1–L3 value-flow engine.
//! Stress-tests edge cases and asserts hard invariants (conservation, determinism, no phantom value).

use std::collections::{HashMap, HashSet};
use std::ops::Neg;

use alloy_primitives::{Address, B256, I256, U256};
use proptest::prelude::*;

use crate::engine::{
    canonicalize_movements, reconstruct_movements, reconstruct_movements_attempted, run, AssetId,
    ExecutionOutcome, FlowState, Movement, MovementSource, RawLog, RawTrace, RawTransaction,
    Transfer,
};

// --- ERC20 Transfer(address,address,uint256) topic0 ---
const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

// ============== Test helpers ==============

fn tx_hash(seed: u8) -> B256 {
    let mut b = [0u8; 32];
    b[0] = seed;
    b[31] = seed;
    B256::from(b)
}

fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

fn topic_from_addr(a: Address) -> [u8; 32] {
    let mut t = [0u8; 32];
    t[12..32].copy_from_slice(a.as_slice());
    t
}

fn topic_from_u256(n: u128) -> [u8; 32] {
    U256::from(n).to_be_bytes::<32>()
}

/// ERC721 Transfer(address,address,uint256): same topic0 as ERC20; tokenId in topics[3].
fn erc721_log(
    collection: Address,
    from: Address,
    to: Address,
    token_id: u128,
    log_index: u32,
) -> RawLog {
    RawLog {
        address: collection,
        topics: vec![
            ERC20_TRANSFER_TOPIC0,
            topic_from_addr(from),
            topic_from_addr(to),
            topic_from_u256(token_id),
        ],
        data: vec![],
        log_index,
    }
}

fn amount_be_bytes(u: u128) -> Vec<u8> {
    let u256 = U256::from(u);
    u256.to_be_bytes::<32>().to_vec()
}

fn raw_tx(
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

fn erc20_log(token: Address, from: Address, to: Address, amount: u128, log_index: u32) -> RawLog {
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

fn trace_call(from: Address, to: Address, value: u128, trace_address: Vec<u32>) -> RawTrace {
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

#[allow(dead_code)]
fn trace_create(
    from: Address,
    created_address: Address,
    value: u128,
    trace_address: Vec<u32>,
) -> RawTrace {
    RawTrace {
        from,
        to: None,
        value: U256::from(value),
        trace_address,
        error: None,
        trace_type: Some("create".to_string()),
        call_type: None,
        created_address: Some(created_address),
        author: None,
        reward_type: None,
        refund_address: None,
        balance: None,
    }
}

/// Selfdestruct / suicide: contract forces ETH to recipient. Recipient must be in trace `to` for reconstruction to emit a movement.
fn trace_selfdestruct(
    from: Address,
    to: Address,
    value: u128,
    trace_address: Vec<u32>,
) -> RawTrace {
    RawTrace {
        from,
        to: Some(to),
        value: U256::from(value),
        trace_address,
        error: None,
        trace_type: Some("selfdestruct".to_string()),
        call_type: None,
        created_address: None,
        author: None,
        reward_type: None,
        refund_address: None,
        balance: None,
    }
}

// ============== Invariant assertions ==============
// When gas is modeled, Sum(NativeEth) should equal -burned_gas. Currently engine does not model gas, so we assert 0.

fn assert_native_eth_conservation(flow: &FlowState) {
    let sum: I256 = flow
        .per_address_asset
        .iter()
        .filter(|((_, asset), _)| matches!(asset, AssetId::NativeEth))
        .map(|(_, e)| e.net)
        .fold(I256::ZERO, |a, b| a.saturating_add(b));
    assert_eq!(
        sum,
        I256::ZERO,
        "Sum(NativeEth deltas) must be 0 (or -burned_gas when gas modeled)"
    );
}

fn assert_erc20_conservation_per_token(flow: &FlowState) {
    let mut by_token: HashMap<Address, I256> = HashMap::new();
    for ((_, asset), e) in &flow.per_address_asset {
        if let AssetId::Erc20(contract) = asset {
            *by_token.entry(*contract).or_insert(I256::ZERO) += e.net;
        }
    }
    for (token, sum) in by_token {
        assert_eq!(
            sum,
            I256::ZERO,
            "Sum(ERC20 deltas) for token {:?} must be 0",
            token
        );
    }
}

fn assert_no_duplicate_transfers(transfers: &[Transfer]) {
    let ids: HashSet<u64> = transfers.iter().map(|t| t.transfer_id).collect();
    assert_eq!(
        ids.len(),
        transfers.len(),
        "No duplicate transfer entries (by transfer_id)"
    );
}

fn assert_flow_hash_deterministic(raw: &RawTransaction) {
    let (_, _, _, _, flow1) = run(raw.clone(), None);
    let (_, _, _, _, flow2) = run(raw.clone(), None);
    assert_eq!(
        flow1.flow_hash, flow2.flow_hash,
        "Deterministic ordering must yield identical flow_hash"
    );
}

fn assert_no_conservation_warnings(flow: &FlowState) {
    assert!(
        flow.conservation_warnings.is_empty(),
        "Conservation warnings (phantom or non-conserving flows): {:?}",
        flow.conservation_warnings
    );
}

fn assert_self_transfer_nets_zero(flow: &FlowState, addr: Address, asset: AssetId) {
    if let Some(e) = flow.per_address_asset.get(&(addr, asset)) {
        assert_eq!(
            e.net,
            I256::ZERO,
            "Self-transfer A→A must net to zero for (addr, asset)"
        );
    }
}

fn run_and_assert_invariants(raw: RawTransaction) -> (ExecutionOutcome, Vec<Transfer>, FlowState) {
    let (outcome, _, _, transfers, flow) = run(raw.clone(), None);
    assert_native_eth_conservation(&flow);
    assert_erc20_conservation_per_token(&flow);
    assert_no_duplicate_transfers(&transfers);
    assert_flow_hash_deterministic(&raw);
    assert_no_conservation_warnings(&flow);
    (outcome, transfers, flow)
}

// ============== 1. WETH unwrap edge cases ==============
// WETH unwrap: contract sends ETH (trace) and burns WETH (ERC20 log: user -> zero address).

#[cfg(test)]
mod weth_unwrap {
    use super::*;

    #[test]
    fn single_weth_unwrap() {
        let user = addr(1);
        let weth = addr(0xee);
        let zero = Address::ZERO;
        let amount = 1_000_000u128;
        let raw = raw_tx(
            tx_hash(1),
            weth,
            Some(user),
            0,
            vec![erc20_log(weth, user, zero, amount, 0)],
            vec![trace_call(weth, user, amount, vec![0])],
        );
        let (_, transfers, _flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            2,
            "Unwrap: one ETH trace (WETH→user) + one ERC20 burn (user→0)"
        );
        let native_out: Vec<_> = transfers
            .iter()
            .filter(|t| t.asset == AssetId::NativeEth)
            .collect();
        let erc20_out: Vec<_> = transfers
            .iter()
            .filter(|t| t.asset == AssetId::Erc20(weth))
            .collect();
        assert_eq!(native_out.len(), 1);
        assert_eq!(erc20_out.len(), 1);
        assert_eq!(native_out[0].to, user);
        assert_eq!(native_out[0].amount, U256::from(amount));
        assert_eq!(erc20_out[0].from, user);
        assert_eq!(erc20_out[0].to, zero);
        let eth_t = native_out[0];
        let burn_t = erc20_out[0];
        assert!(
            eth_t.execution_index < burn_t.execution_index,
            "ETH trace leg should sort before hosted WETH burn log in unified timeline"
        );
        assert!(eth_t.trace_raw_index.is_some());
        assert_eq!(burn_t.log_index, Some(0));
    }

    #[test]
    fn multiple_unwraps_same_tx() {
        let user = addr(1);
        let weth = addr(0xee);
        let zero = Address::ZERO;
        let a1 = 100u128;
        let a2 = 200u128;
        let raw = raw_tx(
            tx_hash(2),
            weth,
            Some(user),
            0,
            vec![
                erc20_log(weth, user, zero, a1, 0),
                erc20_log(weth, user, zero, a2, 1),
            ],
            vec![
                trace_call(weth, user, a1, vec![0]),
                trace_call(weth, user, a2, vec![1]),
            ],
        );
        let (_, transfers, _) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 4);
    }

    #[test]
    fn wrap_and_unwrap_same_tx() {
        let user = addr(1);
        let weth = addr(0xee);
        let zero = Address::ZERO;
        let amount = 500u128;
        let raw = raw_tx(
            tx_hash(3),
            user,
            Some(weth),
            amount,
            vec![erc20_log(weth, zero, user, amount, 0)],
            vec![trace_call(user, weth, amount, vec![])],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 2);
        let user_native = flow.per_address_asset.get(&(user, AssetId::NativeEth));
        let user_weth = flow.per_address_asset.get(&(user, AssetId::Erc20(weth)));
        assert!(
            user_native.map(|e| e.net) == Some(I256::ZERO)
                || user_weth.map(|e| e.net) == Some(I256::from_raw(U256::from(amount)))
        );
    }

    #[test]
    fn partial_unwrap() {
        let user = addr(1);
        let weth = addr(0xee);
        let zero = Address::ZERO;
        let unwrap_amount = 300u128;
        let raw = raw_tx(
            tx_hash(4),
            weth,
            Some(user),
            0,
            vec![erc20_log(weth, user, zero, unwrap_amount, 0)],
            vec![trace_call(weth, user, unwrap_amount, vec![0])],
        );
        let (_, transfers, _) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            2,
            "Partial unwrap: one ETH trace + one ERC20 burn"
        );
    }
}

/// Documents that merge walks **trace index order** (native leg then hosted logs per row), not two global phases.
#[cfg(test)]
mod execution_timeline_merge {
    use super::*;

    /// True when some log-sourced movement appears before some trace-sourced movement and vice versa.
    fn ordering_interleaves_trace_and_log(movements: &[Movement]) -> bool {
        let trace_ix: Vec<usize> = movements
            .iter()
            .enumerate()
            .filter(|(_, m)| m.movement_source == MovementSource::Trace)
            .map(|(i, _)| i)
            .collect();
        let log_ix: Vec<usize> = movements
            .iter()
            .enumerate()
            .filter(|(_, m)| m.movement_source == MovementSource::Log)
            .map(|(i, _)| i)
            .collect();
        if trace_ix.is_empty() || log_ix.is_empty() {
            return false;
        }
        let min_t = *trace_ix.iter().min().unwrap();
        let max_t = *trace_ix.iter().max().unwrap();
        let min_l = *log_ix.iter().min().unwrap();
        let max_l = *log_ix.iter().max().unwrap();
        min_l < max_t && min_t < max_l
    }

    #[test]
    fn log_at_early_trace_row_precedes_native_at_later_row() {
        let user = addr(1);
        let token = addr(0xaa);
        let pool = addr(10);
        // Index 0: call token with 0 ETH → no movement; one ERC20 log hosted here.
        // Index 1: pool → user native transfer (value-bearing row later in array).
        let raw = raw_tx(
            tx_hash(0x7e),
            user,
            Some(token),
            0,
            vec![erc20_log(token, user, pool, 50, 0)],
            vec![
                trace_call(user, token, 0, vec![0]),
                trace_call(pool, user, 100, vec![1]),
            ],
        );
        let (_, transfers, _) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 2);
        let erc20_t = transfers
            .iter()
            .find(|t| t.asset == AssetId::Erc20(token))
            .unwrap();
        let eth_t = transfers
            .iter()
            .find(|t| t.asset == AssetId::NativeEth)
            .unwrap();
        assert!(
            erc20_t.execution_index < eth_t.execution_index,
            "expected per-row walk: row-0 logs before row-1 native (not 'all traces then all logs')"
        );
    }

    /// Two trace rows each emit native then hosted ERC-20 → merged order must be T,L,T,L (not two global buckets).
    #[test]
    fn merged_stream_interleaves_trace_and_log_sources() {
        let user = addr(1);
        let t1 = addr(0xa1);
        let t2 = addr(0xa2);
        let raw = raw_tx(
            tx_hash(0x80),
            user,
            Some(t1),
            0,
            vec![
                erc20_log(t1, user, addr(5), 50, 0),
                erc20_log(t2, user, addr(6), 60, 1),
            ],
            vec![
                trace_call(user, t1, 10, vec![0]),
                trace_call(user, t2, 20, vec![1]),
            ],
        );
        let movements = canonicalize_movements(reconstruct_movements(&raw));
        assert_eq!(movements.len(), 4);
        assert!(
            ordering_interleaves_trace_and_log(&movements),
            "expected trace and log sources to interleave in merged order"
        );
        let sources: Vec<MovementSource> = movements.iter().map(|m| m.movement_source).collect();
        assert_eq!(
            sources,
            vec![
                MovementSource::Trace,
                MovementSource::Log,
                MovementSource::Trace,
                MovementSource::Log,
            ]
        );
    }
}

// ============== 2. Multi-hop swap ==============
// A → Pool1 → Pool2 → Pool3 → B. No duplicated intermediate flows; only real capital deltas.

#[cfg(test)]
mod multi_hop_swap {
    use super::*;

    #[test]
    fn three_hop_eth_flow() {
        let a = addr(1);
        let p1 = addr(10);
        let p2 = addr(11);
        let p3 = addr(12);
        let b = addr(2);
        let amount = 1_000u128;
        let raw = raw_tx(
            tx_hash(10),
            a,
            Some(p1),
            0,
            vec![],
            vec![
                trace_call(a, p1, amount, vec![0]),
                trace_call(p1, p2, amount, vec![0, 0]),
                trace_call(p2, p3, amount, vec![0, 0, 0]),
                trace_call(p3, b, amount, vec![0, 0, 0, 0]),
            ],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            4,
            "Four internal ETH moves (no tx value to avoid double-count)"
        );
        let a_net = flow
            .per_address_asset
            .get(&(a, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let b_net = flow
            .per_address_asset
            .get(&(b, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(a_net, I256::from_raw(U256::from(amount)).neg());
        assert_eq!(b_net, I256::from_raw(U256::from(amount)));
    }
}

// ============== Contract creation ==============
// Tx with to=None and root "create" trace: no tx-value path; root trace is allowed so value flow is recorded → PureTransfer (not Complex).

#[cfg(test)]
mod contract_creation {
    use super::*;

    #[test]
    fn root_create_trace_produces_transfer_and_flow() {
        let eoa = addr(1);
        let created = addr(0xca);
        let value = 100u128;
        let raw = raw_tx(
            tx_hash(98),
            eoa,
            None, // contract creation: no raw.to
            value,
            vec![],
            vec![trace_create(eoa, created, value, vec![])], // root create (trace_address empty)
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            1,
            "Root create trace must produce one movement"
        );
        assert_eq!(transfers[0].from, eoa);
        assert_eq!(transfers[0].to, created);
        assert_eq!(transfers[0].asset, AssetId::NativeEth);
        assert_eq!(transfers[0].amount, U256::from(value));
        let eoa_net = flow
            .per_address_asset
            .get(&(eoa, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let created_net = flow
            .per_address_asset
            .get(&(created, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(eoa_net, (-I256::from_raw(U256::from(value))));
        assert_eq!(created_net, I256::from_raw(U256::from(value)));
    }
}

// ============== Selfdestruct / force ETH ==============
// Contract A self-destructs and forces ETH to B. Reconstruction must emit one movement when trace has type selfdestruct/suicide and recipient in to.

#[cfg(test)]
mod selfdestruct_trace {
    use super::*;

    #[test]
    fn selfdestruct_produces_one_transfer_and_flow() {
        let contract = addr(0xcc);
        let recipient = addr(0xdd);
        let amount = 500u128;
        let raw = raw_tx(
            tx_hash(99),
            addr(1),
            Some(addr(2)),
            0,
            vec![],
            vec![trace_selfdestruct(contract, recipient, amount, vec![0])],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 1, "One movement from selfdestruct trace");
        assert_eq!(transfers[0].from, contract);
        assert_eq!(transfers[0].to, recipient);
        assert_eq!(transfers[0].asset, AssetId::NativeEth);
        assert_eq!(transfers[0].amount, U256::from(amount));
        let out = flow
            .per_address_asset
            .get(&(contract, AssetId::NativeEth))
            .map(|e| e.gross_out)
            .unwrap_or(U256::ZERO);
        let inp = flow
            .per_address_asset
            .get(&(recipient, AssetId::NativeEth))
            .map(|e| e.gross_in)
            .unwrap_or(U256::ZERO);
        assert_eq!(out, U256::from(amount), "Contract has outflow");
        assert_eq!(inp, U256::from(amount), "Recipient has inflow");
    }
}

// ============== 3. Flash loan cycle ==============
// Borrow 1_000_000, repay 1_000_900, keep 900 profit. Loan principal nets to zero; only profit remains.

#[cfg(test)]
mod flash_loan {
    use super::*;

    #[test]
    fn flash_loan_repay_and_profit() {
        let pool = addr(50);
        let user = addr(1);
        let token = addr(0xaa);
        let borrow = 1_000_000u128;
        let repay = 1_000_900u128;
        let raw = raw_tx(
            tx_hash(20),
            pool,
            Some(user),
            0,
            vec![
                erc20_log(token, pool, user, borrow, 0),
                erc20_log(token, user, pool, repay, 1),
            ],
            vec![],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 2);
        let pool_net = flow
            .per_address_asset
            .get(&(pool, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let user_net = flow
            .per_address_asset
            .get(&(user, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(pool_net, I256::from_raw(U256::from(900u128)));
        assert_eq!(user_net, (-I256::from_raw(U256::from(900u128))));
    }
}

// ============== 4. Builder payment ==============
// ETH tip to builder; multiple tips; tip from contract vs EOA. Pure NativeEth transfer.

#[cfg(test)]
mod builder_payment {
    use super::*;

    #[test]
    fn single_builder_tip_tx_value() {
        let eoa = addr(1);
        let builder = addr(0x0b);
        let tip = 100u128;
        let raw = raw_tx(tx_hash(30), eoa, Some(builder), tip, vec![], vec![]);
        let (_, transfers, _flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 1);
        assert_eq!(transfers[0].asset, AssetId::NativeEth);
        assert_eq!(transfers[0].from, eoa);
        assert_eq!(transfers[0].to, builder);
        assert_eq!(transfers[0].amount, U256::from(tip));
    }

    #[test]
    fn multiple_builder_payments_via_traces() {
        let eoa = addr(1);
        let b1 = addr(0x0b);
        let b2 = addr(0x0c);
        let raw = raw_tx(
            tx_hash(31),
            eoa,
            Some(addr(99)),
            0,
            vec![],
            vec![
                trace_call(eoa, b1, 10, vec![0]),
                trace_call(eoa, b2, 20, vec![1]),
            ],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            2,
            "Root trace (empty trace_address) is skipped by engine; use child traces"
        );
        let n1 = flow
            .per_address_asset
            .get(&(b1, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let n2 = flow
            .per_address_asset
            .get(&(b2, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(n1, I256::from_raw(U256::from(10u128)));
        assert_eq!(n2, I256::from_raw(U256::from(20u128)));
    }
}

// ============== 5. Fee-on-transfer ERC20 ==============
// Transfer 100, receiver gets 97, 3 burned. Sum(token deltas) == 0 (with explicit burn log if modeled).

#[cfg(test)]
mod fee_on_transfer {
    use super::*;

    #[test]
    fn fee_on_transfer_single_log_sender_receiver() {
        let token = addr(0xbb);
        let from = addr(1);
        let to = addr(2);
        let amount = 100u128;
        let raw = raw_tx(
            tx_hash(40),
            from,
            Some(addr(0)),
            0,
            vec![erc20_log(token, from, to, amount, 0)],
            vec![],
        );
        let (_, _, flow) = run_and_assert_invariants(raw);
        let from_net = flow
            .per_address_asset
            .get(&(from, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let to_net = flow
            .per_address_asset
            .get(&(to, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(from_net.saturating_add(to_net), I256::ZERO);
    }

    #[test]
    fn fee_on_transfer_with_explicit_burn_log() {
        let token = addr(0xbb);
        let from = addr(1);
        let to = addr(2);
        let burn = Address::ZERO;
        let raw = raw_tx(
            tx_hash(41),
            from,
            Some(addr(0)),
            0,
            vec![
                erc20_log(token, from, to, 97, 0),
                erc20_log(token, from, burn, 3, 1),
            ],
            vec![],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            2,
            "Two movements: to receiver and to zero (burn)"
        );
        assert_no_conservation_warnings(&flow);
        let to_in = flow
            .per_address_asset
            .get(&(to, AssetId::Erc20(token)))
            .map(|e| e.gross_in)
            .unwrap_or(U256::ZERO);
        let from_out = flow
            .per_address_asset
            .get(&(from, AssetId::Erc20(token)))
            .map(|e| e.gross_out)
            .unwrap_or(U256::ZERO);
        assert_eq!(to_in, U256::from(97u128));
        assert_eq!(from_out, U256::from(100u128));
    }
}

// ============== NFT (ERC721) transfer ==============

#[cfg(test)]
mod nft_transfer {
    use super::*;

    #[test]
    fn erc721_log_produces_nft_movement() {
        let collection = addr(0xc1);
        let from = addr(1);
        let to = addr(2);
        let token_id = 42u128;
        let raw = raw_tx(
            tx_hash(50),
            from,
            Some(addr(0)),
            0,
            vec![erc721_log(collection, from, to, token_id, 0)],
            vec![],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 1);
        match &transfers[0].asset {
            AssetId::Nft(c, id) => {
                assert_eq!(c, &collection);
                assert_eq!(id, &U256::from(token_id));
            }
            _ => panic!("expected Nft asset"),
        }
        assert_eq!(transfers[0].from, from);
        assert_eq!(transfers[0].to, to);
        assert_eq!(transfers[0].amount, U256::from(1u8));
        let to_in = flow
            .per_address_asset
            .get(&(to, AssetId::Nft(collection, U256::from(token_id))))
            .map(|e| e.gross_in)
            .unwrap_or(U256::ZERO);
        assert_eq!(to_in, U256::from(1u8));
    }
}

// ============== 6. Self transfer ==============
// A → A must not change FlowState (net zero for that address/asset).

#[cfg(test)]
mod self_transfer {
    use super::*;

    #[test]
    fn self_transfer_erc20_nets_zero() {
        let token = addr(0xcc);
        let a = addr(1);
        let raw = raw_tx(
            tx_hash(50),
            a,
            Some(a),
            0,
            vec![erc20_log(token, a, a, 1000, 0)],
            vec![],
        );
        let (_, _, flow) = run_and_assert_invariants(raw);
        assert_self_transfer_nets_zero(&flow, a, AssetId::Erc20(token));
    }

    #[test]
    fn self_transfer_native_eth_nets_zero() {
        let a = addr(1);
        let raw = raw_tx(
            tx_hash(51),
            a,
            Some(a),
            100,
            vec![],
            vec![trace_call(a, a, 100, vec![0])],
        );
        let (_, _, flow) = run_and_assert_invariants(raw);
        assert_self_transfer_nets_zero(&flow, a, AssetId::NativeEth);
    }
}

// ============== 7. Reentrancy simulation ==============
// Contract sends token to user; callback sends back. Final net reflects real state.

#[cfg(test)]
mod reentrancy {
    use super::*;

    #[test]
    fn reentrancy_contract_sends_then_callback_returns() {
        let token = addr(0xdd);
        let contract = addr(10);
        let user = addr(1);
        let amount = 500u128;
        let raw = raw_tx(
            tx_hash(60),
            contract,
            Some(user),
            0,
            vec![
                erc20_log(token, contract, user, amount, 0),
                erc20_log(token, user, contract, amount, 1),
            ],
            vec![],
        );
        let (_, _, flow) = run_and_assert_invariants(raw);
        let c_net = flow
            .per_address_asset
            .get(&(contract, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let u_net = flow
            .per_address_asset
            .get(&(user, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(c_net, I256::ZERO);
        assert_eq!(u_net, I256::ZERO);
    }
}

// ============== Failed traces ==============
// Failed traces must not affect state (reconstruction skips when trace.error.is_some()).

#[cfg(test)]
mod failed_traces {
    use super::*;

    #[test]
    fn failed_trace_ignored_successful_trace_counted() {
        let a = addr(1);
        let b = addr(2);
        let c = addr(3);
        let mut fail_trace = trace_call(a, b, 500, vec![0]);
        fail_trace.error = Some("Reverted".to_string());
        let raw = raw_tx(
            tx_hash(75),
            a,
            Some(c),
            0,
            vec![],
            vec![fail_trace, trace_call(a, c, 100, vec![1])],
        );
        let (_, transfers, _flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            1,
            "Failed trace must not produce a transfer"
        );
        assert_eq!(transfers[0].amount, U256::from(100u128));
    }
}

// ============== Failed transaction (reverted) ==============
// Reverted tx (status 0) must produce no movements/transfers (institutional semantics).

#[cfg(test)]
mod failed_transaction {
    use super::*;

    #[test]
    fn reverted_tx_produces_no_movements() {
        let a = addr(1);
        let b = addr(2);
        let mut raw = raw_tx(
            tx_hash(76),
            a,
            Some(b),
            100,
            vec![],
            vec![trace_call(a, b, 100, vec![0])],
        );
        raw.status = 0;
        let (outcome, transfers, flow) = run_and_assert_invariants(raw);
        assert!(
            !outcome.is_success(),
            "Reverted tx must yield Reverted outcome"
        );
        assert_eq!(outcome.gas_used(), U256::ZERO, "Test uses default gas_used");
        assert_eq!(transfers.len(), 0, "Reverted tx must produce no transfers");
        assert!(
            flow.per_address_asset.is_empty(),
            "Reverted tx must produce no flow"
        );
    }

    #[test]
    fn attempted_reconstruction_returns_movements_for_reverted_tx() {
        let a = addr(1);
        let b = addr(2);
        let mut raw = raw_tx(
            tx_hash(77),
            a,
            Some(b),
            100,
            vec![],
            vec![trace_call(a, b, 100, vec![0])],
        );
        raw.status = 0;
        let attempted = reconstruct_movements_attempted(&raw);
        assert!(
            !attempted.is_empty(),
            "Attempted reconstruction must return movements that would have occurred"
        );
        assert_eq!(attempted[0].from, a);
        assert_eq!(attempted[0].to, b);
        assert_eq!(attempted[0].amount, U256::from(100u128));
    }
}

// ============== Gas as metadata only ==============
// Gas is never part of L3 flow or primitives; it is extracted as GasAccounting only.

#[cfg(test)]
mod gas_metadata {
    use super::*;

    #[test]
    fn gas_is_metadata_not_in_flow() {
        let a = addr(1);
        let b = addr(2);
        let mut raw = raw_tx(
            tx_hash(78),
            a,
            Some(b),
            0,
            vec![],
            vec![trace_call(a, b, 50, vec![0])],
        );
        raw.gas_used = U256::from(100_000u64);
        raw.effective_gas_price = U256::from(20_000_000_000u64); // 20 gwei
        let (_, gas, _, transfers, _flow) = run(raw, None);
        assert_eq!(gas.gas_used, U256::from(100_000u64));
        assert_eq!(
            gas.proposer_reward,
            U256::from(100_000u64) * U256::from(20_000_000_000u64)
        );
        let burn_transfers: Vec<_> = transfers.iter().filter(|t| t.to == Address::ZERO).collect();
        assert_eq!(
            burn_transfers.len(),
            0,
            "Gas must not appear as transfer to ZERO"
        );
    }
}

// ============== 8. Zero-value transfers ==============
// Must be ignored by reconstruction (no movement/transfer).

#[cfg(test)]
mod zero_value {
    use super::*;

    #[test]
    fn zero_value_trace_ignored() {
        let a = addr(1);
        let b = addr(2);
        let raw = raw_tx(
            tx_hash(70),
            a,
            Some(b),
            0,
            vec![],
            vec![trace_call(a, b, 0, vec![])],
        );
        let (_, transfers, _) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 0);
    }

    #[test]
    fn zero_value_erc20_log_ignored() {
        let token = addr(0xee);
        let a = addr(1);
        let b = addr(2);
        let raw = raw_tx(
            tx_hash(71),
            a,
            Some(b),
            0,
            vec![erc20_log(token, a, b, 0, 0)],
            vec![],
        );
        let (_, transfers, _) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 0);
    }
}

// ============== 9. Native ETH refund ==============
// Trace where contract sends ETH back to caller. Conservation.

#[cfg(test)]
mod native_refund {
    use super::*;

    #[test]
    fn contract_refunds_eth_to_caller() {
        let user = addr(1);
        let contract = addr(10);
        let sent = 1000u128;
        let refund = 200u128;
        let raw = raw_tx(
            tx_hash(80),
            user,
            Some(contract),
            0,
            vec![],
            vec![
                trace_call(user, contract, sent, vec![0]),
                trace_call(contract, user, refund, vec![0, 0]),
            ],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(
            transfers.len(),
            2,
            "User→contract send + contract→user refund (no tx value to avoid double-count)"
        );
        let user_net = flow
            .per_address_asset
            .get(&(user, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let contract_net = flow
            .per_address_asset
            .get(&(contract, AssetId::NativeEth))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(user_net, I256::from_raw(U256::from(sent - refund)).neg());
        assert_eq!(contract_net, I256::from_raw(U256::from(sent - refund)));
    }
}

// ============== 10. ERC20 fake log ==============
// Malicious token emitting Transfer without real balance change. Engine trusts logs per spec; conservation still holds.

#[cfg(test)]
mod erc20_fake_log {
    use super::*;

    #[test]
    fn single_fake_transfer_log_conservation() {
        let token = addr(0xff);
        let from = addr(1);
        let to = addr(2);
        let amount = 1000u128;
        let raw = raw_tx(
            tx_hash(90),
            from,
            Some(addr(0)),
            0,
            vec![erc20_log(token, from, to, amount, 0)],
            vec![],
        );
        let (_, transfers, flow) = run_and_assert_invariants(raw);
        assert_eq!(transfers.len(), 1);
        let from_net = flow
            .per_address_asset
            .get(&(from, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        let to_net = flow
            .per_address_asset
            .get(&(to, AssetId::Erc20(token)))
            .map(|e| e.net)
            .unwrap_or(I256::ZERO);
        assert_eq!(from_net.saturating_add(to_net), I256::ZERO);
    }
}

// ============== Property-based tests ==============
// Random addresses and transfers; conservation and flow_hash stability.

#[cfg(test)]
mod proptest_invariants {
    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(100))]

        #[test]
        fn conservation_random_erc20_transfers(
            num_logs in 1u32..20u32,
            seed in 0u64..u64::MAX,
        ) {
            let token = addr(0xaa);
            let mut logs = Vec::new();
            for i in 0..num_logs {
                let from_byte = ((seed >> (i * 3)) & 0xff) as u8;
                let to_byte = ((seed >> (i * 3 + 8)) & 0xff) as u8;
                if from_byte == to_byte {
                    continue;
                }
                let from = addr(from_byte);
                let to = addr(to_byte);
                let amount = (seed % 1_000_000) as u128 + 1;
                logs.push(erc20_log(token, from, to, amount, i));
            }
            if logs.is_empty() {
                return Ok(());
            }
            let raw = raw_tx(tx_hash((seed & 0xff) as u8), addr(0), Some(addr(1)), 0, logs, vec![]);
            let (_, _, flow) = run_and_assert_invariants(raw);
            assert_erc20_conservation_per_token(&flow);
            assert_native_eth_conservation(&flow);
        }

        #[test]
        fn flow_hash_stable_across_run_twice(
            value in 0u128..100_000u128,
            seed in 0u8..255u8,
        ) {
            let from = addr(1);
            let to = addr(2);
            let raw = raw_tx(tx_hash(seed), from, Some(to), value, vec![], vec![]);
            assert_flow_hash_deterministic(&raw);
        }
    }
}
