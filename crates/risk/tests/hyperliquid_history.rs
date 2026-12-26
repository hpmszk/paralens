//! Replaying an account's history up to its liquidation, on made-up accounts
//! small enough to work out by hand.

use paralens_risk::hyperliquid::history::{replay, AccountHistory, HistoryRefusal};
use paralens_risk::hyperliquid::rules::Markets;
use paralens_risk::hyperliquid::wire::Meta;
use serde_json::{json, Value};

fn markets() -> Markets {
    let meta: Meta = serde_json::from_value(json!({
        "universe": [
            {"name": "AAA", "maxLeverage": 10, "marginTableId": 10},
            {"name": "BBB", "maxLeverage": 10, "marginTableId": 10},
        ],
        "marginTables": [],
        "collateralToken": 0,
    }))
    .unwrap();
    Markets::new([&meta])
}

fn fill(time: u64, coin: &str, side: &str, px: &str, start: &str, liquidation: Value) -> Value {
    json!({
        "coin": coin, "px": px, "sz": "1", "side": side, "time": time,
        "startPosition": start, "dir": "x", "fee": "0", "feeToken": "USDC",
        "liquidation": liquidation,
    })
}

fn liquidated_at(mark: &str) -> Value {
    json!({"liquidatedUser": "me", "markPx": mark, "method": "market"})
}

/// Deposits 20, buys 1 AAA at 100, and is liquidated.
///
/// Equity is 20 + (p - 100); maintenance is 5% of p. They meet at
/// 80 / 0.95 = 84.2105…
fn history(mark: &str, balance_now: &str) -> Value {
    json!({
        "user": "me",
        "mode": "unifiedAccount",
        "fills": [
            fill(3, "AAA", "A", mark, "1", liquidated_at(mark)),
            fill(2, "AAA", "B", "100", "0", Value::Null),
        ],
        "ledger": [{"time": 1, "delta": {"type": "deposit", "usdc": "20"}}],
        "funding": [],
        "perp": {
            "crossMarginSummary": {"accountValue": "0", "totalRawUsd": "0"},
            "crossMaintenanceMarginUsed": "0", "assetPositions": [], "time": 9,
        },
        "spot": {"balances": [
            {"coin": "USDC", "token": 0, "total": balance_now},
            {"coin": "+568940", "total": "19477.0"},
        ]},
    })
}

fn run(history: Value) -> Result<paralens_risk::hyperliquid::history::Replay, HistoryRefusal> {
    let history: AccountHistory = serde_json::from_value(history).unwrap();
    replay(&history, &markets())
}

#[test]
fn threshold_comes_from_cash_flows_alone() {
    let result = run(history("84", "4")).unwrap();
    assert_eq!(result.events.len(), 1);
    let event = &result.events[0];
    assert_eq!(event.threshold.round_dp(4).to_string(), "84.2105");
    // 84 is 0.25% past 84.2105 for a long.
    assert!((event.gap_pct - -0.25).abs() < 1e-9, "{}", event.gap_pct);
}

#[test]
fn a_liquidation_before_the_threshold_has_a_positive_gap() {
    let result = run(history("90", "10")).unwrap();
    assert!(result.events[0].gap_pct > 6.0);
}

#[test]
fn funding_moves_the_threshold() {
    let mut with_funding = history("84", "3");
    with_funding["funding"] = json!([{"time": 2, "delta": {"usdc": "-1"}}]);
    let result = run(with_funding).unwrap();
    assert_eq!(
        result.events[0].threshold.round_dp(4).to_string(),
        "85.2632"
    );
}

#[test]
fn a_balance_that_does_not_reconcile_is_refused() {
    assert_eq!(
        run(history("84", "5")),
        Err(HistoryRefusal::DoesNotReconcile)
    );
}

#[test]
fn a_missing_fill_is_refused() {
    let mut broken = history("84", "4");
    broken["fills"].as_array_mut().unwrap().pop();
    assert_eq!(run(broken), Err(HistoryRefusal::BrokenPositionChain));
}

#[test]
fn an_unknown_ledger_entry_is_refused() {
    let mut unknown = history("84", "4");
    unknown["ledger"][0]["delta"]["type"] = json!("somethingNew");
    assert_eq!(run(unknown), Err(HistoryRefusal::UnknownLedgerEntry));
}

#[test]
fn a_truncated_history_is_refused() {
    let mut long = history("84", "4");
    long["fills"] = Value::Null;
    assert_eq!(run(long), Err(HistoryRefusal::TooLong));
}

#[test]
fn a_liquidation_with_other_positions_open_is_skipped() {
    let mut two = history("84", "4");
    two["fills"] = json!([
        fill(5, "BBB", "A", "50", "1", Value::Null),
        fill(4, "AAA", "A", "84", "1", liquidated_at("84")),
        fill(3, "BBB", "B", "50", "0", Value::Null),
        fill(2, "AAA", "B", "100", "0", Value::Null),
    ]);
    let result = run(two).unwrap();
    assert!(result.events.is_empty());
    assert_eq!(result.skipped_multiple_positions, 1);
}
