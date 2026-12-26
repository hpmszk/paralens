//! `paralens risk watch`: the forward test. The judgement is all in
//! `paralens_risk::hyperliquid::watch`; this decides what to read next within
//! the venue's rate limit, and writes the log.
//!
//! The log holds addresses. It stays on the machine that records it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use paralens_risk::hyperliquid::rules::Markets;
use paralens_risk::hyperliquid::watch::{
    pools, score, Marks, Record, SeenLiquidation, Tracker, ALERT_BUFFER, CLEAR_BUFFER,
};
use paralens_risk::hyperliquid::wire::{AccountCapture, AccountMode, Meta};
use serde_json::{json, Value};

use super::{now_ms, read, sample, write, Info};

/// Exchanges whose marks are fetched: the main one and the largest
/// builder-deployed one. Accounts with positions elsewhere are not followed.
const FOLLOWED: [&str; 2] = ["", "xyz"];
/// How often every followed account is re-valued.
const MARKS_EVERY: Duration = Duration::from_secs(10);
/// A longer gap between marks than this goes in the log.
const BLIND_AFTER_MS: u64 = 60_000;
/// Accounts further from liquidation than this are not worth the requests.
const KEEP_BUFFER: f64 = 0.20;
const RULES_EVERY: Duration = Duration::from_secs(3600);
const ALIVE_EVERY: Duration = Duration::from_secs(600);
/// Addresses looked at and not followed are not looked at again until this many
/// have piled up, which takes some hours.
const MAX_REJECTED: usize = 50_000;

#[derive(clap::Args)]
pub struct WatchArgs {
    /// Holds the log (`events.jsonl`) and the accounts to resume with.
    #[arg(long, default_value = "tmp/risk/watch")]
    dir: PathBuf,
    /// Stop after this long. Runs until stopped when absent.
    #[arg(long)]
    hours: Option<f64>,
    #[arg(long, default_value_t = 1500)]
    max_accounts: usize,
}

/// How old an account's state may get, by how close it is to liquidation.
fn max_age_ms(buffer: f64) -> u64 {
    if buffer <= CLEAR_BUFFER.max(ALERT_BUFFER) {
        30_000
    } else if buffer <= 0.05 {
        120_000
    } else if buffer <= 0.10 {
        600_000
    } else {
        1_800_000
    }
}

struct Watcher {
    info: Info,
    log: File,
    tracker: Tracker,
    exchanges: Vec<String>,
    markets: Markets,
    modes: BTreeMap<String, AccountMode>,
    /// Markets still to look for traders in, this round.
    round: Vec<String>,
    rounds: u64,
    candidates: BTreeSet<String>,
    rejected: BTreeSet<String>,
    marks_at: Option<u64>,
}

impl Watcher {
    fn record(&mut self, records: &[Record]) -> Result<()> {
        for record in records {
            let mut line = serde_json::to_vec(record)?;
            line.push(b'\n');
            self.log.write_all(&line).context("writing the log")?;
        }
        Ok(())
    }

    async fn load_rules(&mut self) -> Result<()> {
        let exchanges: BTreeMap<String, Meta> = self.info.exchanges().await?;
        self.markets = Markets::new(exchanges.values());
        self.exchanges = exchanges.keys().cloned().collect();
        let open: BTreeSet<String> = exchanges
            .iter()
            .filter(|(name, _)| FOLLOWED.contains(&name.as_str()))
            .flat_map(|(_, meta)| &meta.universe)
            .filter(|market| !market.is_delisted)
            .map(|market| market.name.clone())
            .collect();
        self.rounds += 1;
        self.round = sample(open, self.rounds, usize::MAX);
        Ok(())
    }

    async fn load_marks(&mut self) -> Result<()> {
        let mut marks = Marks::new();
        for exchange in FOLLOWED {
            let (meta, contexts): (Meta, Vec<Value>) = self
                .info
                .get(json!({"type": "metaAndAssetCtxs", "dex": exchange}), 20)
                .await?;
            for (market, context) in meta.universe.iter().zip(&contexts) {
                if let Some(mark) = context["markPx"].as_str().and_then(|px| px.parse().ok()) {
                    marks.insert(market.name.clone(), mark);
                }
            }
        }
        let now = now_ms()?;
        if let Some(from) = self.marks_at.replace(now) {
            if now.saturating_sub(from) > BLIND_AFTER_MS {
                self.record(&[Record::Blind { from, time: now }])?;
            }
        }
        let records = self.tracker.update_marks(now, marks);
        self.record(&records)
    }

    /// Accounts whose state is too old for how close they are, closest first.
    fn due(&self, now: u64) -> Vec<String> {
        let mut due: Vec<(bool, f64, &String)> = self
            .tracker
            .addresses()
            .filter_map(|address| {
                let (read_at, waiting) = self.tracker.last_read(address)?;
                let buffer = self.tracker.buffer(address).unwrap_or(1.0);
                let age = now.saturating_sub(read_at);
                (waiting || age >= max_age_ms(buffer)).then_some((!waiting, buffer, address))
            })
            .collect();
        due.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        due.into_iter().map(|(_, _, a)| a.clone()).collect()
    }

    fn reject(&mut self, address: &str) {
        if self.rejected.len() >= MAX_REJECTED {
            self.rejected.clear();
        }
        self.modes.remove(address);
        self.rejected.insert(address.to_owned());
    }

    async fn mode(&mut self, address: &str) -> Result<AccountMode> {
        if let Some(mode) = self.modes.get(address) {
            return Ok(*mode);
        }
        let body = json!({"type": "userAbstraction", "user": address});
        let mode = self.info.get(body, 20).await?;
        self.modes.insert(address.to_owned(), mode);
        Ok(mode)
    }

    async fn refresh(&mut self, address: &str) -> Result<()> {
        let waiting = self.tracker.last_read(address).is_some_and(|(_, w)| w);
        let followed: Vec<String> = FOLLOWED.map(str::to_owned).to_vec();
        // A call about to be judged is checked on the whole account.
        let exchanges = if waiting {
            self.exchanges.clone()
        } else {
            followed
        };
        let mode = self.mode(address).await?;
        let read_at = now_ms()?;
        let account = self.info.state(address, mode, &exchanges).await?;
        self.apply(address, read_at, &account).await
    }

    async fn apply(&mut self, address: &str, read_at: u64, account: &AccountCapture) -> Result<()> {
        let fresh = match pools(account, &self.markets) {
            Ok(fresh) if !holds_elsewhere(account) => fresh,
            _ => {
                let records = self.tracker.drop_account(now_ms()?, address);
                self.record(&records)?;
                self.reject(address);
                return Ok(());
            }
        };
        let liquidations = match self.tracker.needs_fills(address, &fresh) {
            Some(since) => self.liquidations(address, since).await?,
            None => Vec::new(),
        };
        let records =
            self.tracker
                .update_account(now_ms()?, read_at, address, fresh, &liquidations);
        self.record(&records)?;
        let far = self
            .tracker
            .buffer(address)
            .is_none_or(|buffer| buffer > KEEP_BUFFER);
        if far {
            let records = self.tracker.drop_account(now_ms()?, address);
            self.record(&records)?;
            self.reject(address);
        }
        Ok(())
    }

    async fn liquidations(&mut self, address: &str, since: u64) -> Result<Vec<SeenLiquidation>> {
        // The two clocks can differ a little; a fill seen twice counts once.
        let start = since.saturating_sub(2_000);
        let fills: Vec<Value> = self
            .info
            .get(
                json!({"type": "userFillsByTime", "user": address, "startTime": start}),
                40,
            )
            .await?;
        Ok(fills
            .iter()
            .filter(|fill| fill["liquidation"]["liquidatedUser"].as_str() == Some(address))
            .filter_map(|fill| {
                Some(SeenLiquidation {
                    time: fill["time"].as_u64()?,
                    coin: fill["coin"].as_str()?.to_owned(),
                    method: fill["liquidation"]["method"].as_str()?.to_owned(),
                })
            })
            .collect())
    }

    /// Look for one more account to follow.
    async fn discover(&mut self) -> Result<()> {
        let Some(address) = self.candidates.pop_first() else {
            let Some(market) = self.round.pop() else {
                return self.load_rules().await;
            };
            let trades: Vec<Value> = self
                .info
                .get(json!({"type": "recentTrades", "coin": market}), 21)
                .await?;
            for user in trades
                .iter()
                .filter_map(|trade| trade["users"].as_array())
                .flatten()
                .filter_map(Value::as_str)
            {
                if !self.tracker.follows(user) && !self.rejected.contains(user) {
                    self.candidates.insert(user.to_owned());
                }
            }
            return Ok(());
        };
        // Cheapest question first, because most accounts fail one: is it near
        // liquidation, does it hold positions on unfollowed exchanges, and only
        // then how its collateral is pooled, which costs the most to ask.
        let read_at = now_ms()?;
        let followed = FOLLOWED.map(str::to_owned);
        let mut account = self
            .info
            .state(&address, AccountMode::Default, &followed)
            .await?;
        if !may_be_close(&account) {
            self.reject(&address);
            return Ok(());
        }
        let others: Vec<String> = self
            .exchanges
            .iter()
            .filter(|name| !followed.contains(name))
            .cloned()
            .collect();
        let elsewhere = self
            .info
            .state(&address, AccountMode::Default, &others)
            .await?;
        account.perp.extend(elsewhere.perp);
        if holds_elsewhere(&account) {
            self.reject(&address);
            return Ok(());
        }
        account.mode = self.mode(&address).await?;
        self.apply(&address, read_at, &account).await
    }
}

/// Whether the account has positions on an exchange whose marks are not read.
fn holds_elsewhere(account: &AccountCapture) -> bool {
    account.perp.iter().any(|(name, state)| {
        !FOLLOWED.contains(&name.as_str()) && !state.asset_positions.is_empty()
    })
}

/// Whether the account could be within [`KEEP_BUFFER`] of liquidation, counting
/// every dollar it has as collateral.
fn may_be_close(account: &AccountCapture) -> bool {
    use paralens_risk::hyperliquid::wire::LeverageKind;
    let positions = || account.perp.values().flat_map(|s| &s.asset_positions);
    if positions().any(|p| p.position.leverage.kind == LeverageKind::Isolated) {
        return true;
    }
    let gross: rust_decimal::Decimal = positions().map(|p| p.position.position_value).sum();
    let spot: rust_decimal::Decimal = account
        .spot
        .balances
        .iter()
        .filter(|balance| balance.token == Some(0))
        .map(|balance| balance.total)
        .sum();
    let perp: rust_decimal::Decimal = account
        .perp
        .values()
        .map(|state| state.cross_margin_summary.account_value)
        .sum();
    !gross.is_zero() && (spot + perp) / gross <= rust_decimal::Decimal::new(35, 2)
}

/// Set once the process is asked to stop.
fn stop_flag() -> Result<Arc<AtomicBool>> {
    use tokio::signal::unix::{signal, SignalKind};
    let flag = Arc::new(AtomicBool::new(false));
    for kind in [SignalKind::interrupt(), SignalKind::terminate()] {
        let mut stream = signal(kind).context("listening for a stop signal")?;
        let flag = Arc::clone(&flag);
        tokio::spawn(async move {
            stream.recv().await;
            flag.store(true, Ordering::Relaxed);
        });
    }
    Ok(flag)
}

pub async fn watch(args: WatchArgs) -> Result<()> {
    if !(1..=10_000).contains(&args.max_accounts) {
        bail!("--max-accounts must be between 1 and 10000");
    }
    std::fs::create_dir_all(&args.dir)
        .with_context(|| format!("creating {}", args.dir.display()))?;
    let events = args.dir.join("events.jsonl");
    let resume = args.dir.join("accounts.json");
    let log = File::options()
        .create(true)
        .append(true)
        .open(&events)
        .with_context(|| format!("opening {}", events.display()))?;
    let mut watcher = Watcher {
        info: Info::new(),
        log,
        tracker: Tracker::default(),
        exchanges: Vec::new(),
        markets: Markets::default(),
        modes: BTreeMap::new(),
        round: Vec::new(),
        rounds: now_ms()?,
        candidates: if resume.exists() {
            read(&resume)?
        } else {
            BTreeSet::new()
        },
        rejected: BTreeSet::new(),
        marks_at: None,
    };
    watcher.load_rules().await?;
    watcher.load_marks().await?;
    watcher.record(&[Record::Started { time: now_ms()? }])?;

    let stop = stop_flag()?;
    let started = Instant::now();
    let limit = args
        .hours
        .map(|hours| Duration::from_secs_f64(hours * 3600.0));
    let (mut marks_at, mut rules_at) = (Instant::now(), Instant::now());
    let mut alive_at: Option<Instant> = None;
    let mut queue: Vec<String> = Vec::new();
    while !stop.load(Ordering::Relaxed) && limit.is_none_or(|limit| started.elapsed() < limit) {
        if alive_at.is_none_or(|at| at.elapsed() >= ALIVE_EVERY) {
            alive_at = Some(Instant::now());
            save(&mut watcher, &resume)?;
        }
        let step = if marks_at.elapsed() >= MARKS_EVERY {
            marks_at = Instant::now();
            let result = watcher.load_marks().await;
            queue = watcher.due(now_ms()?);
            queue.reverse();
            result
        } else if let Some(address) = queue.pop() {
            watcher.refresh(&address).await
        } else if rules_at.elapsed() >= RULES_EVERY {
            rules_at = Instant::now();
            watcher.load_rules().await
        } else if watcher.tracker.len() < args.max_accounts {
            watcher.discover().await
        } else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            Ok(())
        };
        if let Err(error) = step {
            // The venue will be unreachable at times over two weeks. Say so, and
            // go on: a `blind` line in the log shows how long it lasted.
            tracing::warn!("{error:#}");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    save(&mut watcher, &resume)?;
    print_score(&args.dir)
}

fn save(watcher: &mut Watcher, resume: &Path) -> Result<()> {
    let accounts = watcher.tracker.len();
    watcher.record(&[Record::Alive {
        time: now_ms()?,
        accounts,
        refused: super::REFUSED.load(Ordering::Relaxed),
    }])?;
    // Candidates too: just after a restart, the accounts to resume with are there.
    let addresses: BTreeSet<&String> = watcher
        .tracker
        .addresses()
        .chain(&watcher.candidates)
        .collect();
    write(resume, &addresses)
}

pub fn print_score(dir: &Path) -> Result<()> {
    let path = dir.join("events.jsonl");
    let file = File::open(&path).with_context(|| format!("opening {}", path.display()))?;
    let mut records: Vec<Record> = Vec::new();
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let line = line?;
        match serde_json::from_str(&line) {
            Ok(record) => records.push(record),
            // A crash can cut a line short. Anything else is worth knowing.
            Err(error) => eprintln!("line {}: skipped: {error}", index + 1),
        }
    }
    println!("{}", serde_json::to_string_pretty(&score(&records))?);
    Ok(())
}
