//! Real accounts, as Hyperliquid returned them, with identities removed. Every
//! margin figure the venue reports must be re-derived from their positions and
//! balances alone.

use std::collections::BTreeSet;

use paralens_risk::hyperliquid::rules::Markets;
use paralens_risk::hyperliquid::snapshot::{check, Agreement, Figure, RefusalReason};
use paralens_risk::hyperliquid::wire::{AccountMode, Capture};
use paralens_verify::content_id;

fn capture() -> Capture {
    serde_json::from_str(include_str!("fixtures/hyperliquid-accounts.json")).unwrap()
}

#[test]
fn every_reported_figure_is_reproduced() {
    let capture = capture();
    let markets = Markets::new(capture.exchanges.values());
    let snapshot = content_id(&capture).unwrap();
    let mut seen = BTreeSet::new();
    for account in &capture.accounts {
        if account.mode == AccountMode::PortfolioMargin {
            continue;
        }
        let result = check(account, &markets, &snapshot);
        assert!(result.refusals.is_empty(), "{}: refused", account.id);
        for comparison in &result.comparisons {
            assert!(
                comparison.agreement.agrees(),
                "{}: {comparison:?}",
                account.id
            );
            if comparison.agreement == Agreement::Same {
                seen.insert(comparison.figure);
            }
        }
    }
    assert_eq!(
        seen,
        BTreeSet::from([
            Figure::LiquidationPriceCross,
            Figure::LiquidationPriceIsolated,
            Figure::CrossMaintenance,
            Figure::AvailableAfterMaintenance,
        ])
    );
}

/// The check must be able to fail: a wrong rule has to show up as a mismatch.
#[test]
fn ignoring_a_positions_own_leverage_limit_is_caught() {
    let mut capture = capture();
    let current: std::collections::BTreeMap<String, u32> = capture.exchanges[""]
        .universe
        .iter()
        .map(|market| (market.name.clone(), market.max_leverage))
        .collect();
    let mut changed = 0;
    for account in &mut capture.accounts {
        for asset in account
            .perp
            .get_mut("")
            .into_iter()
            .flat_map(|state| &mut state.asset_positions)
        {
            let market = current[&asset.position.coin];
            if asset.position.max_leverage != market {
                asset.position.max_leverage = market;
                changed += 1;
            }
        }
    }
    assert!(changed > 0, "the fixture must hold such a position");
    let markets = Markets::new(capture.exchanges.values());
    let snapshot = content_id(&capture).unwrap();
    let disagrees = capture.accounts.iter().any(|account| {
        check(account, &markets, &snapshot)
            .comparisons
            .iter()
            .any(|comparison| !comparison.agreement.agrees())
    });
    assert!(disagrees);
}

#[test]
fn portfolio_margin_is_refused_not_guessed() {
    let capture = capture();
    let markets = Markets::new(capture.exchanges.values());
    let account = capture
        .accounts
        .iter()
        .find(|account| account.mode == AccountMode::PortfolioMargin)
        .unwrap();
    let result = check(account, &markets, &content_id(&capture).unwrap());
    assert!(result.comparisons.is_empty());
    assert_eq!(result.refusals[0].reason, RefusalReason::PortfolioMargin);
}

#[test]
fn an_unlisted_market_refuses_the_whole_account() {
    let mut capture = capture();
    let account = capture.accounts.remove(0);
    let result = check(
        &account,
        &Markets::default(),
        &content_id(&account).unwrap(),
    );
    assert!(result.comparisons.is_empty());
    assert_eq!(result.refusals[0].reason, RefusalReason::UnknownMarket);
}
