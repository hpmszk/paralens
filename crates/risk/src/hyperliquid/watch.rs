//! Predict liquidations before they happen, and keep score.
//!
//! [`Tracker`] holds the last known state of many accounts and re-values it at
//! every new set of mark prices, using our rules alone. It says two things, each
//! written down before the outcome is known:
//!
//! * an **alert**: a pool's buffer has fallen to [`ALERT_BUFFER`];
//! * a **crossing**: the buffer is gone, so Hyperliquid should liquidate now.
//!
//! What then happens is read from the account's own fills. A crossing that a
//! fresh read of the account confirms, and that no liquidation follows within
//! [`GRACE_MS`], is a false alarm. A liquidation with no alert before it is a
//! miss. Both are recorded as readily as a success.
//!
//! The tracker is pure: time, prices and account state are handed to it.

use std::collections::BTreeMap;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::hyperliquid::rules::Markets;
use crate::hyperliquid::snapshot::RefusalReason;
use crate::hyperliquid::wire::{AccountCapture, AccountMode, LeverageKind, WirePosition};
use crate::margin::MarginTable;

/// Alert when equity exceeds maintenance by at most this share of notional: an
/// adverse move of about 1% liquidates.
pub const ALERT_BUFFER: f64 = 0.01;
/// An alert ends as recovered above this. Higher than [`ALERT_BUFFER`], so an
/// account hovering at the line is one alert and not many.
pub const CLEAR_BUFFER: f64 = 0.02;
/// How long after a confirmed crossing a liquidation still counts as its result.
pub const GRACE_MS: u64 = 5 * 60_000;
/// Liquidation fills of one market closer together than this are one event.
const SAME_EVENT_MS: u64 = 60_000;

/// Mark price by market.
pub type Marks = BTreeMap<String, Decimal>;

#[derive(Debug, Clone, PartialEq)]
struct Held {
    size: Decimal,
    table: MarginTable,
}

/// Collateral and the positions it backs. Equity is `cash + size * mark`, so it
/// can be re-valued at any price without asking the venue again.
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    cash: Decimal,
    positions: BTreeMap<String, Held>,
}

impl Pool {
    /// Equity above maintenance, as a share of notional. Negative means our
    /// rules say the pool is liquidatable. `None` without a mark for every
    /// position.
    #[must_use]
    pub fn buffer(&self, marks: &Marks) -> Option<f64> {
        let (mut free, mut gross) = (self.cash, Decimal::ZERO);
        for (coin, held) in &self.positions {
            let value = held.size * marks.get(coin)?;
            free += value - held.table.maintenance(value.abs());
            gross += value.abs();
        }
        free.checked_div(gross)?.to_f64()
    }
}

/// The pools of one account, by a stable name: `cross:<exchange>` or, when
/// unified, `cross:token<index>`; `isolated:<market>`.
///
/// # Errors
/// When the account holds something the rules do not cover. The whole account is
/// then left out, since a pool with a missing part is a wrong pool.
pub fn pools(
    account: &AccountCapture,
    markets: &Markets,
) -> Result<BTreeMap<String, Pool>, RefusalReason> {
    let unified = match account.mode {
        AccountMode::Default => false,
        AccountMode::UnifiedAccount => true,
        AccountMode::PortfolioMargin => return Err(RefusalReason::PortfolioMargin),
        AccountMode::Unknown => return Err(RefusalReason::UnknownAccountMode),
    };
    let mut out: BTreeMap<String, Pool> = BTreeMap::new();
    // What a unified balance holds beyond its pool's cash: isolated equity, and
    // the current value of the cross positions.
    let mut elsewhere: BTreeMap<u32, Decimal> = BTreeMap::new();
    for (exchange, state) in &account.perp {
        for WirePosition {
            coin,
            szi,
            position_value,
            max_leverage,
            leverage,
            ..
        } in state.asset_positions.iter().map(|asset| &asset.position)
        {
            let table = markets
                .for_position(coin, *max_leverage)
                .ok_or(RefusalReason::UnknownMarket)?;
            let (_, token) = markets.current(coin).ok_or(RefusalReason::UnknownMarket)?;
            let value = if szi.is_sign_negative() {
                -*position_value
            } else {
                *position_value
            };
            let (name, cash) = match leverage.kind {
                LeverageKind::Isolated => {
                    let cash = leverage.raw_usd.ok_or(RefusalReason::MissingState)?;
                    *elsewhere.entry(token).or_default() += cash + value;
                    (format!("isolated:{coin}"), cash)
                }
                LeverageKind::Cross if unified => {
                    *elsewhere.entry(token).or_default() += value;
                    (format!("cross:token{token}"), Decimal::ZERO)
                }
                LeverageKind::Cross => (
                    format!("cross:{exchange}"),
                    state.cross_margin_summary.total_raw_usd,
                ),
            };
            out.entry(name)
                .or_insert_with(|| Pool {
                    cash,
                    positions: BTreeMap::new(),
                })
                .positions
                .insert(coin.clone(), Held { size: *szi, table });
        }
    }
    if unified {
        for (token, used) in elsewhere {
            if let Some(pool) = out.get_mut(&format!("cross:token{token}")) {
                let total: Decimal = account
                    .spot
                    .balances
                    .iter()
                    .filter(|balance| balance.token == Some(token))
                    .map(|balance| balance.total)
                    .sum();
                pool.cash = total - used;
            }
        }
    }
    Ok(out)
}

/// A liquidation read from the account's fills.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenLiquidation {
    pub time: u64,
    pub coin: String,
    pub method: String,
}

/// How an alert ended without a liquidation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// The buffer rose above [`CLEAR_BUFFER`]: prices moved back, or the owner
    /// added collateral or cut the position.
    Recovered,
    /// The owner closed the position.
    Closed,
    /// The account could no longer be followed.
    Lost,
}

/// One line of the log. Times are Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Record {
    /// The recorder started. Alerts still open before this line were cut off.
    Started { time: u64 },
    /// Proof the recorder was alive, and how many accounts it followed.
    Alive {
        time: u64,
        accounts: usize,
        /// Requests the venue refused since the recorder started.
        refused: u64,
    },
    /// No marks arrived between `from` and `time`, so nothing could be called.
    Blind { from: u64, time: u64 },
    Alert {
        time: u64,
        account: String,
        pool: String,
        buffer: f64,
    },
    Crossed {
        time: u64,
        account: String,
        pool: String,
        buffer: f64,
    },
    /// A read of the account taken after the crossing still shows no buffer.
    Confirmed {
        time: u64,
        account: String,
        pool: String,
        buffer: f64,
    },
    /// No liquidation within [`GRACE_MS`] of a confirmed crossing.
    FalseAlarm {
        time: u64,
        account: String,
        pool: String,
    },
    Liquidated {
        /// When Hyperliquid liquidated, not when we noticed.
        time: u64,
        account: String,
        pool: String,
        coin: String,
        method: String,
        alerted_at: Option<u64>,
        crossed_at: Option<u64>,
    },
    Ended {
        time: u64,
        account: String,
        pool: String,
        ending: Ending,
    },
}

#[derive(Debug, Clone, Default)]
struct Episode {
    alerted_at: u64,
    crossed_at: Option<u64>,
    confirmed_at: Option<u64>,
    false_alarm: bool,
}

#[derive(Debug, Clone)]
struct Tracked {
    pools: BTreeMap<String, Pool>,
    read_at: u64,
    episodes: BTreeMap<String, Episode>,
    last_liquidation: BTreeMap<String, u64>,
}

/// See the [module documentation](self).
#[derive(Debug, Default)]
pub struct Tracker {
    accounts: BTreeMap<String, Tracked>,
    marks: Marks,
}

impl Tracker {
    #[must_use]
    pub fn len(&self) -> usize {
        self.accounts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    #[must_use]
    pub fn follows(&self, account: &str) -> bool {
        self.accounts.contains_key(account)
    }

    pub fn addresses(&self) -> impl Iterator<Item = &String> {
        self.accounts.keys()
    }

    /// The smallest buffer among an account's pools at the latest marks.
    #[must_use]
    pub fn buffer(&self, account: &str) -> Option<f64> {
        let pools = &self.accounts.get(account)?.pools;
        pools
            .values()
            .filter_map(|pool| pool.buffer(&self.marks))
            .min_by(f64::total_cmp)
    }

    /// When `account` was last read, and whether a crossing awaits a fresh read.
    #[must_use]
    pub fn last_read(&self, account: &str) -> Option<(u64, bool)> {
        let tracked = self.accounts.get(account)?;
        let waiting = tracked
            .episodes
            .values()
            .any(|e| e.crossed_at.is_some() && e.confirmed_at.is_none());
        Some((tracked.read_at, waiting))
    }

    /// If `fresh` shows a position smaller than before, the time from which the
    /// account's fills must be read to learn why.
    #[must_use]
    pub fn needs_fills(&self, account: &str, fresh: &BTreeMap<String, Pool>) -> Option<u64> {
        let tracked = self.accounts.get(account)?;
        let size_in = |pools: &BTreeMap<String, Pool>, coin: &str| {
            pools
                .values()
                .filter_map(|pool| pool.positions.get(coin))
                .map(|held| held.size)
                .sum::<Decimal>()
        };
        let reduced =
            tracked
                .pools
                .values()
                .flat_map(|pool| &pool.positions)
                .any(|(coin, held)| {
                    let now = size_in(fresh, coin);
                    now.abs() < held.size.abs() || now * held.size < Decimal::ZERO
                });
        reduced.then_some(tracked.read_at)
    }

    /// Re-value every account at new marks.
    pub fn update_marks(&mut self, now: u64, marks: Marks) -> Vec<Record> {
        self.marks.extend(marks);
        let mut out = Vec::new();
        for (address, tracked) in &mut self.accounts {
            evaluate(now, address, tracked, &self.marks, &mut out);
        }
        out
    }

    /// Replace an account's state with one requested at `read_at`.
    /// `liquidations` are those found in its fills since the previous read.
    pub fn update_account(
        &mut self,
        now: u64,
        read_at: u64,
        account: &str,
        fresh: BTreeMap<String, Pool>,
        liquidations: &[SeenLiquidation],
    ) -> Vec<Record> {
        let mut out = Vec::new();
        let tracked = self
            .accounts
            .entry(account.to_owned())
            .or_insert_with(|| Tracked {
                pools: BTreeMap::new(),
                read_at,
                episodes: BTreeMap::new(),
                last_liquidation: BTreeMap::new(),
            });
        for liquidation in liquidations {
            // Only positions we had seen count, for or against us.
            let Some(pool) = tracked
                .pools
                .iter()
                .find(|(_, pool)| pool.positions.contains_key(&liquidation.coin))
                .map(|(name, _)| name.clone())
            else {
                continue;
            };
            let previous = tracked
                .last_liquidation
                .insert(liquidation.coin.clone(), liquidation.time);
            if previous.is_some_and(|p| liquidation.time.saturating_sub(p) <= SAME_EVENT_MS) {
                // The rest of a liquidation already recorded: an alert reopened
                // on what was left is not a prediction of its own.
                tracked.episodes.remove(&pool);
                continue;
            }
            let episode = tracked.episodes.remove(&pool);
            out.push(Record::Liquidated {
                time: liquidation.time,
                account: account.to_owned(),
                pool,
                coin: liquidation.coin.clone(),
                method: liquidation.method.clone(),
                alerted_at: episode.as_ref().map(|e| e.alerted_at),
                crossed_at: episode.and_then(|e| e.crossed_at),
            });
        }
        tracked.pools = fresh;
        tracked.read_at = read_at;
        let pools = &tracked.pools;
        tracked.episodes.retain(|name, _| {
            let open = pools.contains_key(name);
            if !open {
                out.push(Record::Ended {
                    time: now,
                    account: account.to_owned(),
                    pool: name.clone(),
                    ending: Ending::Closed,
                });
            }
            open
        });
        evaluate(now, account, tracked, &self.marks, &mut out);
        out
    }

    /// Stop following an account.
    pub fn drop_account(&mut self, now: u64, account: &str) -> Vec<Record> {
        let Some(tracked) = self.accounts.remove(account) else {
            return Vec::new();
        };
        tracked
            .episodes
            .into_keys()
            .map(|pool| Record::Ended {
                time: now,
                account: account.to_owned(),
                pool,
                ending: Ending::Lost,
            })
            .collect()
    }
}

fn evaluate(now: u64, address: &str, tracked: &mut Tracked, marks: &Marks, out: &mut Vec<Record>) {
    for (name, pool) in &tracked.pools {
        let Some(buffer) = pool.buffer(marks) else {
            continue;
        };
        let (account, pool) = (address.to_owned(), name.clone());
        if !tracked.episodes.contains_key(name) {
            if buffer > ALERT_BUFFER {
                continue;
            }
            tracked.episodes.insert(
                name.clone(),
                Episode {
                    alerted_at: now,
                    ..Episode::default()
                },
            );
            out.push(Record::Alert {
                time: now,
                account: account.clone(),
                pool: pool.clone(),
                buffer,
            });
        }
        let Some(episode) = tracked.episodes.get_mut(name) else {
            continue;
        };
        if buffer < 0.0 {
            let crossed_at = *episode.crossed_at.get_or_insert_with(|| {
                out.push(Record::Crossed {
                    time: now,
                    account: account.clone(),
                    pool: pool.clone(),
                    buffer,
                });
                now
            });
            if episode.confirmed_at.is_none() && tracked.read_at > crossed_at {
                episode.confirmed_at = Some(now);
                out.push(Record::Confirmed {
                    time: now,
                    account: account.clone(),
                    pool: pool.clone(),
                    buffer,
                });
            }
        }
        // Judged only on a read taken after the grace period, so a liquidation
        // we have not noticed yet is never called a false alarm.
        let overdue = episode
            .confirmed_at
            .is_some_and(|confirmed| tracked.read_at > confirmed + GRACE_MS);
        if overdue && !episode.false_alarm {
            episode.false_alarm = true;
            out.push(Record::FalseAlarm {
                time: now,
                account: account.clone(),
                pool: pool.clone(),
            });
        }
        // A confirmed crossing stays open until it is judged, even if prices
        // recover first.
        let judged = episode.confirmed_at.is_none() || episode.false_alarm;
        if buffer > CLEAR_BUFFER && judged {
            tracked.episodes.remove(name);
            out.push(Record::Ended {
                time: now,
                account,
                pool,
                ending: Ending::Recovered,
            });
        }
    }
}

/// The score so far, with no addresses in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Score {
    pub first_record: Option<u64>,
    pub last_record: Option<u64>,
    pub starts: usize,
    /// Time without marks while running. Time stopped is not counted here.
    pub blind_seconds: u64,
    /// Most accounts followed at once.
    pub most_accounts: usize,
    pub alerts: usize,
    pub alerted_accounts: usize,
    /// Liquidations of positions the recorder had seen open.
    pub liquidations: usize,
    pub liquidated_accounts: usize,
    /// Of those, how many had an alert before Hyperliquid acted.
    pub alerted_before: usize,
    /// Of those, how many had also been called as crossed before.
    pub crossed_before: usize,
    /// Alert to liquidation, in seconds: 10th, 50th and 90th percentile.
    pub lead_seconds: Option<[u64; 3]>,
    /// Pools called as crossed, however that ended.
    pub crossings: usize,
    /// Crossings a fresh read of the account confirmed.
    pub confirmed: usize,
    /// Confirmed crossings that ended in liquidation.
    pub confirmed_liquidated: usize,
    /// Confirmed crossings with no liquidation in time.
    pub false_alarms: usize,
    /// How alerts ended without a liquidation.
    pub ended: BTreeMap<Ending, usize>,
}

/// Score a log. Records must be in the order they were written.
#[must_use]
pub fn score(records: &[Record]) -> Score {
    let mut out = Score::default();
    let mut alerted = std::collections::BTreeSet::new();
    let mut liquidated = std::collections::BTreeSet::new();
    let mut confirmed: std::collections::BTreeSet<(&str, &str)> = Default::default();
    let mut leads = Vec::new();
    for record in records {
        let time = match record {
            Record::Started { time }
            | Record::Alive { time, .. }
            | Record::Blind { time, .. }
            | Record::Alert { time, .. }
            | Record::Crossed { time, .. }
            | Record::Confirmed { time, .. }
            | Record::FalseAlarm { time, .. }
            | Record::Liquidated { time, .. }
            | Record::Ended { time, .. } => *time,
        };
        out.first_record = Some(out.first_record.map_or(time, |first| first.min(time)));
        out.last_record = Some(out.last_record.map_or(time, |last| last.max(time)));
        match record {
            Record::Started { .. } => {
                out.starts += 1;
                confirmed.clear();
            }
            Record::Alive { accounts, .. } => out.most_accounts = out.most_accounts.max(*accounts),
            Record::Blind { from, .. } => out.blind_seconds += time.saturating_sub(*from) / 1000,
            Record::Alert { account, .. } => {
                out.alerts += 1;
                alerted.insert(account);
            }
            Record::Crossed { .. } => out.crossings += 1,
            Record::Confirmed { account, pool, .. } => {
                out.confirmed += 1;
                confirmed.insert((account, pool));
            }
            Record::FalseAlarm { account, pool, .. } => {
                out.false_alarms += 1;
                confirmed.remove(&(account.as_str(), pool.as_str()));
            }
            Record::Liquidated {
                account,
                pool,
                alerted_at,
                crossed_at,
                ..
            } => {
                out.liquidations += 1;
                liquidated.insert(account);
                if let Some(lead) = alerted_at.and_then(|at| time.checked_sub(at)) {
                    out.alerted_before += 1;
                    leads.push(lead / 1000);
                }
                if crossed_at.is_some_and(|at| at <= time) {
                    out.crossed_before += 1;
                }
                if confirmed.remove(&(account.as_str(), pool.as_str())) {
                    out.confirmed_liquidated += 1;
                }
            }
            Record::Ended {
                account,
                pool,
                ending,
                ..
            } => {
                *out.ended.entry(*ending).or_default() += 1;
                confirmed.remove(&(account.as_str(), pool.as_str()));
            }
        }
    }
    out.alerted_accounts = alerted.len();
    out.liquidated_accounts = liquidated.len();
    leads.sort_unstable();
    let at = |percent: usize| leads.get((leads.len().saturating_sub(1)) * percent / 100);
    if let (Some(low), Some(mid), Some(high)) = (at(10), at(50), at(90)) {
        out.lead_seconds = Some([*low, *mid, *high]);
    }
    out
}
