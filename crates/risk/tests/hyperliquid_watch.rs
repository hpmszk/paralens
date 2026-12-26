//! The forward test's bookkeeping. Each way a prediction can turn out must be
//! recorded as what it was, failures included.

use std::collections::BTreeMap;

use paralens_risk::hyperliquid::rules::Markets;
use paralens_risk::hyperliquid::snapshot::check;
use paralens_risk::hyperliquid::watch::{
    pools, score, Ending, Marks, Pool, Record, SeenLiquidation, Tracker, GRACE_MS,
};
use paralens_risk::hyperliquid::wire::{AccountCapture, AccountMode, Capture, Meta};
use paralens_verify::content_id;
use serde_json::json;

fn markets() -> Markets {
    let meta: Meta = serde_json::from_value(json!({
        "universe": [{"name": "AAA", "maxLeverage": 10, "marginTableId": 10}],
        "marginTables": [], "collateralToken": 0,
    }))
    .unwrap();
    Markets::new([&meta])
}

/// Long `size` AAA, bought at 100 with 20 of collateral per unit. Liquidatable
/// below 80 / 0.95 = 84.21.
fn long(size: u32) -> BTreeMap<String, Pool> {
    let account: AccountCapture = serde_json::from_value(json!({
        "id": "a", "mode": "default",
        "perp": {"": {
            "crossMarginSummary": {
                "accountValue": "0",
                "totalRawUsd": format!("-{}", 80 * size),
            },
            "crossMaintenanceMarginUsed": "0", "time": 0,
            "assetPositions": if size == 0 { json!([]) } else { json!([{"position": {
                "coin": "AAA", "szi": size.to_string(), "positionValue": (100 * size).to_string(),
                "liquidationPx": null, "maxLeverage": 10, "leverage": {"type": "cross"},
            }}]) },
        }},
    }))
    .unwrap();
    pools(&account, &markets()).unwrap()
}

fn mark(price: &str) -> Marks {
    BTreeMap::from([("AAA".to_owned(), price.parse().unwrap())])
}

fn liquidation(time: u64) -> SeenLiquidation {
    SeenLiquidation {
        time,
        coin: "AAA".into(),
        method: "market".into(),
    }
}

/// Followed since t=0 at a price of 100, far from liquidation.
fn tracker() -> Tracker {
    let mut tracker = Tracker::default();
    assert!(tracker.update_marks(0, mark("100")).is_empty());
    assert!(tracker.update_account(0, 0, "a", long(1), &[]).is_empty());
    tracker
}

#[test]
fn a_liquidation_called_in_advance() {
    let mut tracker = tracker();
    let mut log = tracker.update_marks(1_000, mark("85"));
    assert!(matches!(log[..], [Record::Alert { time: 1_000, .. }]));
    log.extend(tracker.update_marks(11_000, mark("84")));
    assert!(matches!(log[1..], [Record::Crossed { time: 11_000, .. }]));
    assert_eq!(tracker.needs_fills("a", &long(0)), Some(0));
    log.extend(tracker.update_account(13_000, 12_500, "a", long(0), &[liquidation(12_000)]));
    assert_eq!(log.len(), 3);

    let score = score(&log);
    assert_eq!((score.liquidations, score.alerted_before), (1, 1));
    assert_eq!(score.crossed_before, 1);
    assert_eq!(score.lead_seconds, Some([11, 11, 11]));
}

#[test]
fn a_liquidation_with_no_alert_is_a_miss() {
    let mut tracker = tracker();
    let log = tracker.update_account(9_000, 9_000, "a", long(0), &[liquidation(8_000)]);
    let score = score(&log);
    assert_eq!((score.liquidations, score.alerted_before), (1, 0));
}

#[test]
fn an_alert_raised_after_the_fact_earns_nothing() {
    let mut tracker = tracker();
    // Liquidated at 5 s, but the alert came at 10 s from a stale state.
    let mut log = tracker.update_marks(10_000, mark("84"));
    log.extend(tracker.update_account(12_000, 11_000, "a", long(0), &[liquidation(5_000)]));
    let score = score(&log);
    assert_eq!((score.liquidations, score.alerted_before), (1, 0));
    assert_eq!((score.crossed_before, score.lead_seconds), (0, None));
}

#[test]
fn a_confirmed_crossing_without_liquidation_is_a_false_alarm() {
    let mut tracker = tracker();
    let mut log = tracker.update_marks(1_000, mark("84"));
    assert_eq!(tracker.last_read("a"), Some((0, true)));
    log.extend(tracker.update_account(2_000, 2_000, "a", long(1), &[]));
    assert!(matches!(log.last(), Some(Record::Confirmed { .. })));
    // Prices recover, which must not hide the wrong call.
    log.extend(tracker.update_marks(3_000, mark("100")));
    assert_eq!(score(&log).false_alarms, 0, "too early to judge");
    let late = 2_000 + GRACE_MS + 1;
    log.extend(tracker.update_account(late, late, "a", long(1), &[]));
    let score = score(&log);
    assert_eq!((score.confirmed, score.false_alarms), (1, 1));
    assert_eq!(score.confirmed_liquidated, 0);
}

#[test]
fn a_crossing_on_stale_state_is_not_confirmed() {
    let mut tracker = tracker();
    let mut log = tracker.update_marks(1_000, mark("84"));
    // The owner had halved the position: the fresh state is not past the line.
    let fresh = {
        let account: AccountCapture = serde_json::from_value(json!({
            "id": "a", "mode": "default",
            "perp": {"": {
                "crossMarginSummary": {"accountValue": "0", "totalRawUsd": "-30"},
                "crossMaintenanceMarginUsed": "0", "time": 0,
                "assetPositions": [{"position": {
                    "coin": "AAA", "szi": "0.5", "positionValue": "42",
                    "liquidationPx": null, "maxLeverage": 10, "leverage": {"type": "cross"},
                }}],
            }},
        }))
        .unwrap();
        pools(&account, &markets()).unwrap()
    };
    log.extend(tracker.update_account(2_000, 2_000, "a", fresh, &[]));
    let score = score(&log);
    assert_eq!((score.crossings, score.confirmed), (1, 0));
    assert_eq!(score.ended, BTreeMap::from([(Ending::Recovered, 1)]));
}

#[test]
fn an_owner_closing_in_time_is_neither_hit_nor_false_alarm() {
    let mut tracker = tracker();
    let mut log = tracker.update_marks(1_000, mark("85"));
    log.extend(tracker.update_account(2_000, 2_000, "a", long(0), &[]));
    let score = score(&log);
    assert_eq!(score.ended, BTreeMap::from([(Ending::Closed, 1)]));
    assert_eq!((score.liquidations, score.false_alarms), (0, 0));
}

#[test]
fn one_liquidation_in_parts_counts_once() {
    let mut tracker = tracker();
    tracker.update_account(100, 100, "a", long(5), &[]);
    let mut log = tracker.update_marks(1_000, mark("84"));
    log.extend(tracker.update_account(2_000, 2_000, "a", long(4), &[liquidation(1_500)]));
    log.extend(tracker.update_account(33_000, 33_000, "a", long(0), &[liquidation(32_000)]));
    assert_eq!(score(&log).liquidations, 1);
}

#[test]
fn time_without_prices_is_reported() {
    let log = [
        Record::Started { time: 0 },
        Record::Blind {
            from: 10_000,
            time: 100_000,
        },
        Record::Blind {
            from: 200_000,
            time: 270_000,
        },
    ];
    assert_eq!(score(&log).blind_seconds, 160);
}

/// The buffer must agree with the figures checked in experiment 1: at the
/// venue's own marks, it is positive for every account the venue leaves open.
#[test]
fn real_accounts_have_the_buffer_their_reported_figures_imply() {
    let capture: Capture =
        serde_json::from_str(include_str!("fixtures/hyperliquid-accounts.json")).unwrap();
    let markets = Markets::new(capture.exchanges.values());
    let id = content_id(&capture).unwrap();
    let mut compared = 0;
    for account in &capture.accounts {
        if account.mode == AccountMode::PortfolioMargin {
            assert!(pools(account, &markets).is_err());
            continue;
        }
        let marks: Marks = account
            .perp
            .values()
            .flat_map(|state| &state.asset_positions)
            .map(|asset| {
                let p = &asset.position;
                (p.coin.clone(), p.position_value / p.szi.abs())
            })
            .collect();
        for pool in pools(account, &markets).unwrap().values() {
            assert!(pool.buffer(&marks).unwrap() > 0.0, "{}", account.id);
            compared += 1;
        }
        assert!(check(account, &markets, &id).refusals.is_empty());
    }
    assert!(compared >= 7, "{compared}");
}
