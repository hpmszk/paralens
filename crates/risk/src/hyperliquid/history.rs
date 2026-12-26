//! Rebuild an account's balance from its public history, then ask whether its
//! past liquidations happened where the margin rules say they should.
//!
//! This is the test against outcomes rather than against another number from
//! the same API. Equity comes from deposits, withdrawals, fills, fees and
//! funding alone. The account is used only if that reconstruction ends at the
//! balance the account really has today.
//!
//! # What a gap means
//!
//! Public history does not say whether a position was cross or isolated, and
//! the derived threshold assumes cross: all of the account's USDC behind the
//! position. An isolated position has less behind it, so it is liquidated
//! *earlier*. The threshold is therefore a last-possible price. A liquidation
//! before it is explained by isolated margin and proves nothing; one well after
//! it contradicts the model.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::hyperliquid::rules::Markets;
use crate::hyperliquid::wire::{AccountMode, ClearinghouseState, SpotState};
use crate::pool::{liquidation_price, Position};

/// USDC's token index.
const USDC: u32 = 0;
/// Fills of one liquidation closer together than this are one event.
const SAME_EVENT_MS: u64 = 60_000;

/// Everything public about one account's past. `fills` is `None` when there are
/// more than the API will return.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountHistory {
    pub user: String,
    pub mode: AccountMode,
    /// Newest first, as the API returns them.
    pub fills: Option<Vec<Fill>>,
    #[serde(default)]
    pub ledger: Vec<LedgerEntry>,
    #[serde(default)]
    pub funding: Vec<FundingEntry>,
    pub perp: Option<ClearinghouseState>,
    #[serde(default)]
    pub spot: SpotState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    pub coin: String,
    pub px: Decimal,
    pub sz: Decimal,
    /// `B` buys, `A` sells.
    pub side: String,
    pub time: u64,
    pub start_position: Decimal,
    pub dir: String,
    pub fee: Decimal,
    pub fee_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub liquidation: Option<Liquidation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Liquidation {
    pub liquidated_user: Option<String>,
    pub mark_px: Decimal,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingEntry {
    pub time: u64,
    pub delta: FundingDelta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingDelta {
    pub usdc: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub time: u64,
    pub delta: serde_json::Value,
}

/// Why an account's history was not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRefusal {
    /// The API no longer returns the account's earliest fills.
    TooLong,
    /// Positions are open now, so today's balance does not isolate cash.
    StillOpen,
    /// A ledger entry of a kind this replay does not handle.
    UnknownLedgerEntry,
    /// Fees or collateral in a token other than USDC.
    NotUsdc,
    /// A fill does not start from the position the previous fills left.
    BrokenPositionChain,
    /// The rebuilt balance is not the account's real one.
    DoesNotReconcile,
}

/// One past liquidation, with the threshold derived for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub time: u64,
    pub coin: String,
    pub method: String,
    /// Mark price Hyperliquid recorded for the liquidation.
    pub mark: Decimal,
    /// Last price at which the account could still be solvent under the rules.
    pub threshold: Decimal,
    /// How much further, in percent, the mark still had to move against the
    /// position to reach the threshold. Negative: it was already past it.
    pub gap_pct: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Replay {
    pub events: Vec<Event>,
    /// Liquidations with other positions open, whose marks at the time are not
    /// in the account's history.
    pub skipped_multiple_positions: usize,
    /// Liquidations in a market with no known schedule or no threshold.
    pub skipped_no_threshold: usize,
}

fn amount(delta: &serde_json::Value, field: &str) -> Option<Decimal> {
    match delta.get(field) {
        None => Some(Decimal::ZERO),
        Some(value) => value.as_str()?.parse().ok(),
    }
}

/// The change in the account's own USDC from one ledger entry, or `None` for a
/// kind of entry this replay does not know.
fn ledger_usdc(delta: &serde_json::Value, user: &str) -> Option<Decimal> {
    let text = |field: &str| delta.get(field).and_then(serde_json::Value::as_str);
    let incoming = text("destination") == Some(user);
    let outgoing = text("user") == Some(user);
    let usdc = amount(delta, "usdc")?;
    let fee = amount(delta, "fee")?;
    Some(match text("type")? {
        "deposit" => usdc,
        "withdraw" => -usdc - fee,
        "internalTransfer" | "subAccountTransfer" => match (outgoing, incoming) {
            (true, true) => Decimal::ZERO,
            (false, true) => usdc,
            _ => -usdc - fee,
        },
        "send" | "spotTransfer" => {
            let is_usdc = text("token") == Some("USDC");
            let moved = if is_usdc {
                amount(delta, "amount")?
            } else {
                Decimal::ZERO
            };
            let fee = if is_usdc || text("feeToken") == Some("USDC") {
                fee
            } else {
                Decimal::ZERO
            };
            match (outgoing, incoming) {
                (true, true) => Decimal::ZERO,
                (false, true) => moved,
                _ => -moved - fee,
            }
        }
        "vaultDeposit" => -usdc,
        "vaultWithdraw" => amount(delta, "netWithdrawnUsd")?,
        // Moves between the account's own balances, stakes HYPE, or only
        // records a liquidation whose fills are counted already.
        "accountClassTransfer" | "cStakingTransfer" | "liquidation" => Decimal::ZERO,
        _ => return None,
    })
}

enum Step<'a> {
    Cash(Decimal),
    Fill(&'a Fill),
}

/// Percent the mark still has to move, against the position, to `threshold`.
fn gap_pct(size: Decimal, mark: Decimal, threshold: Decimal) -> f64 {
    use rust_decimal::prelude::{Signed, ToPrimitive};
    let gap = (mark / threshold - Decimal::ONE) * size.signum() * Decimal::ONE_HUNDRED;
    gap.to_f64().unwrap_or(f64::NAN)
}

/// Replay `history` and derive the threshold for each liquidation in it.
///
/// Uses the *current* margin schedules: Hyperliquid does not publish old ones,
/// so a market whose limits changed since the event is judged on the new ones.
///
/// # Errors
/// When the history is incomplete, or does not rebuild today's balance.
pub fn replay(history: &AccountHistory, markets: &Markets) -> Result<Replay, HistoryRefusal> {
    let (Some(fills), Some(perp)) = (&history.fills, &history.perp) else {
        return Err(HistoryRefusal::TooLong);
    };
    let mut steps: Vec<(u64, u8, Step<'_>)> = Vec::new();
    for entry in &history.ledger {
        let usdc =
            ledger_usdc(&entry.delta, &history.user).ok_or(HistoryRefusal::UnknownLedgerEntry)?;
        steps.push((entry.time, 0, Step::Cash(usdc)));
    }
    for entry in &history.funding {
        steps.push((entry.time, 1, Step::Cash(entry.delta.usdc)));
    }
    for fill in fills.iter().rev() {
        steps.push((fill.time, 2, Step::Fill(fill)));
    }
    // Stable: fills in the same millisecond keep the order they happened in.
    steps.sort_by_key(|(time, kind, _)| (*time, *kind));

    // `cash` counts what positions cost, so equity is `cash + size * mark`.
    let mut cash = Decimal::ZERO;
    let mut open: BTreeMap<&str, Decimal> = BTreeMap::new();
    let mut last_event: BTreeMap<&str, u64> = BTreeMap::new();
    let mut out = Replay::default();
    for (time, _, step) in steps {
        let fill = match step {
            Step::Cash(usdc) => {
                cash += usdc;
                continue;
            }
            Step::Fill(fill) => fill,
        };
        let signed = if fill.side == "B" { fill.sz } else { -fill.sz };
        let spot = matches!(fill.dir.as_str(), "Buy" | "Sell" | "Spot Dust Conversion");
        if fill.fee_token == "USDC" {
            cash -= fill.fee;
        } else if !spot {
            return Err(HistoryRefusal::NotUsdc);
        }
        if spot {
            cash -= signed * fill.px;
            continue;
        }
        let known = markets.current(&fill.coin);
        if known.is_some_and(|(_, token)| token != USDC) {
            return Err(HistoryRefusal::NotUsdc);
        }
        let size = open.get(fill.coin.as_str()).copied().unwrap_or_default();
        if size != fill.start_position {
            return Err(HistoryRefusal::BrokenPositionChain);
        }
        let own = fill
            .liquidation
            .as_ref()
            .filter(|l| l.liquidated_user.as_deref() == Some(history.user.as_str()));
        if let Some(liquidation) = own {
            let previous = last_event.insert(&fill.coin, time);
            if previous.is_none_or(|previous| time - previous > SAME_EVENT_MS) {
                if open.len() == 1 && !size.is_zero() {
                    // The fee and price of the closing fill come after the
                    // decision to liquidate, so equity is taken before them.
                    let fee = if fill.fee_token == "USDC" {
                        fill.fee
                    } else {
                        Decimal::ZERO
                    };
                    let equity = cash + fee + size * liquidation.mark_px;
                    match known.and_then(|(table, _)| {
                        let position = Position {
                            size,
                            mark: liquidation.mark_px,
                            table: table.clone(),
                        };
                        liquidation_price(&position, equity - position.maintenance())
                    }) {
                        Some(threshold) => out.events.push(Event {
                            time,
                            coin: fill.coin.clone(),
                            method: liquidation.method.clone(),
                            mark: liquidation.mark_px,
                            threshold,
                            gap_pct: gap_pct(size, liquidation.mark_px, threshold),
                        }),
                        None => out.skipped_no_threshold += 1,
                    }
                } else {
                    out.skipped_multiple_positions += 1;
                }
            }
        }
        cash -= signed * fill.px;
        let left = size + signed;
        if left.is_zero() {
            open.remove(fill.coin.as_str());
        } else {
            open.insert(&fill.coin, left);
        }
    }

    if !open.is_empty() || !perp.asset_positions.is_empty() {
        return Err(HistoryRefusal::StillOpen);
    }
    let mut now: Decimal = history
        .spot
        .balances
        .iter()
        .filter(|balance| balance.token == Some(USDC))
        .map(|balance| balance.total)
        .sum();
    if history.mode == AccountMode::Default {
        now += perp.cross_margin_summary.account_value;
    }
    // Two cents, or a tenth of a percent on larger balances.
    let tolerance = Decimal::new(2, 2) + now.abs() * Decimal::new(1, 3);
    if (now - cash).abs() > tolerance {
        return Err(HistoryRefusal::DoesNotReconcile);
    }
    Ok(out)
}
