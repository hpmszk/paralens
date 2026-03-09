//! Level 7 — Cross-protocol simulation: Uniswap V2/V3, Curve-like, Aave, Compound-like.
//! Build fake logs/traces that mimic protocol transfer patterns; run classifier; assert invariant and expected primitives.

mod common;

use common::{addr, erc20_log, raw_tx, trace_call, tx_hash};
use paralens::engine::PrimitiveKind;
use paralens::{run_with_primitives, validate_primitive_deltas};

fn assert_invariant(raw: paralens::engine::RawTransaction) {
    let (_, _, _, transfers, flow, primitives) = run_with_primitives(raw, None);
    if !transfers.is_empty() {
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}

/// Uniswap V2 style: user sends tokenA to pair, pair sends tokenB to user. Two Transfer logs + optional call trace.
#[test]
fn cross_protocol_uniswap_v2_swap_invariant_exchange() {
    let user = addr(1);
    let pair = addr(10);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let logs = vec![
        erc20_log(token_a, user, pair, 100, 0),
        erc20_log(token_b, pair, user, 200, 1),
    ];
    let traces = vec![trace_call(user, pair, 0, vec![0])];
    let raw = raw_tx(tx_hash(1), user, Some(pair), 0, logs, traces);
    assert_invariant(raw.clone());
    let (_, _, _, _, _, primitives) = run_with_primitives(raw, None);
    let has_exchange = primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange);
    assert!(
        has_exchange,
        "Uniswap V2 swap should be classified as Exchange"
    );
}

/// Uniswap V3 style: same economic shape (token in, token out via pool).
#[test]
fn cross_protocol_uniswap_v3_swap_invariant_exchange() {
    let user = addr(1);
    let pool = addr(11);
    let token_a = addr(0xa1);
    let token_b = addr(0xb1);
    let logs = vec![
        erc20_log(token_a, user, pool, 500, 0),
        erc20_log(token_b, pool, user, 1200, 1),
    ];
    let traces = vec![trace_call(user, pool, 0, vec![0])];
    let raw = raw_tx(tx_hash(2), user, Some(pool), 0, logs, traces);
    assert_invariant(raw.clone());
    let (_, _, _, _, _, primitives) = run_with_primitives(raw, None);
    assert!(primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange));
}

/// Curve-like: multi-pool routing, multiple Transfer logs (token A → pool1 → pool2 → user token B).
#[test]
fn cross_protocol_curve_like_multi_pool_invariant() {
    let user = addr(1);
    let pool1 = addr(20);
    let pool2 = addr(21);
    let token_a = addr(0xca);
    let token_b = addr(0xcb);
    let logs = vec![
        erc20_log(token_a, user, pool1, 1000, 0),
        erc20_log(token_a, pool1, pool2, 1000, 1),
        erc20_log(token_b, pool2, user, 1050, 2),
    ];
    let traces = vec![
        trace_call(user, pool1, 0, vec![0]),
        trace_call(pool1, pool2, 0, vec![0, 0]),
    ];
    let raw = raw_tx(tx_hash(3), user, Some(pool1), 0, logs, traces);
    assert_invariant(raw);
}

/// Aave flash loan: pool → user, user → pool same asset, same amount. RoundTripSameAsset.
#[test]
fn cross_protocol_aave_flash_loan_invariant_roundtrip() {
    let user = addr(1);
    let pool = addr(30);
    let token = addr(0xaa);
    let amount = 1_000_000u128;
    let logs = vec![
        erc20_log(token, pool, user, amount, 0),
        erc20_log(token, user, pool, amount, 1),
    ];
    let traces = vec![trace_call(user, pool, 0, vec![0])];
    let raw = raw_tx(tx_hash(4), user, Some(pool), 0, logs, traces);
    assert_invariant(raw.clone());
    let (_, _, _, _, _, primitives) = run_with_primitives(raw, None);
    let round_trip = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset);
    assert!(round_trip, "Aave flash loan should be RoundTripSameAsset");
}

/// Aave supply: user → pool single asset. SingleAssetOutflow or Inflow.
#[test]
fn cross_protocol_aave_supply_invariant() {
    let user = addr(1);
    let pool = addr(30);
    let token = addr(0xaa);
    let logs = vec![erc20_log(token, user, pool, 500, 0)];
    let traces = vec![trace_call(user, pool, 0, vec![0])];
    let raw = raw_tx(tx_hash(5), user, Some(pool), 0, logs, traces);
    assert_invariant(raw);
}

/// Compound-like: cToken Transfer (ERC20) user → market. Single-asset outflow.
#[test]
fn cross_protocol_compound_supply_invariant() {
    let user = addr(1);
    let c_token = addr(0xcc);
    let logs = vec![erc20_log(c_token, user, c_token, 100, 0)];
    let traces = vec![trace_call(user, c_token, 0, vec![0])];
    let raw = raw_tx(tx_hash(6), user, Some(c_token), 0, logs, traces);
    assert_invariant(raw);
}

/// Nested calls: user → router → pool A → pool B → user. Multiple hops, classifier must not crash.
#[test]
fn cross_protocol_nested_routing_invariant() {
    let user = addr(1);
    let router = addr(40);
    let pool_a = addr(41);
    let pool_b = addr(42);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let logs = vec![
        erc20_log(token_a, user, router, 100, 0),
        erc20_log(token_a, router, pool_a, 100, 1),
        erc20_log(token_b, pool_a, pool_b, 200, 2),
        erc20_log(token_b, pool_b, user, 195, 3),
    ];
    let traces = vec![
        trace_call(user, router, 0, vec![0]),
        trace_call(router, pool_a, 0, vec![0, 0]),
        trace_call(pool_a, pool_b, 0, vec![0, 0, 0]),
    ];
    let raw = raw_tx(tx_hash(7), user, Some(router), 0, logs, traces);
    assert_invariant(raw);
}
