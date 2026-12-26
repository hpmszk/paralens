//! `paralens risk`: fetch public Hyperliquid state, re-derive its margin
//! figures, and compare. Fetching and checking are separate commands, so a
//! check can be repeated offline on the same bytes.
//!
//! Captures hold addresses next to their positions. They are scratch data:
//! write them under `tmp/`, and never commit one.

mod stream;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use clap::Subcommand;
use paralens_risk::hyperliquid::history::{replay, AccountHistory, HistoryRefusal};
use paralens_risk::hyperliquid::rules::Markets;
use paralens_risk::hyperliquid::snapshot::{check, Summary};
use paralens_risk::hyperliquid::wire::{AccountCapture, AccountMode, Capture, Meta};
use paralens_risk::hyperliquid::INFO_URL;
use paralens_verify::content_id;
use paralens_verify::determinism::content_id_bytes;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// Hyperliquid allows 1200 request weight a minute per IP; stay under it.
const WEIGHT_PER_MINUTE: u64 = 1000;
/// `userFills` returns at most this many, so a full page means more exist.
const FILLS_PAGE: usize = 2000;
/// Page size of the time-ranged endpoints.
const RANGE_PAGE: usize = 500;

#[derive(Subcommand)]
pub enum RiskCommand {
    /// Derive one account's margin figures now and print them beside the
    /// venue's.
    Account { address: String },
    /// Save the state of recently active accounts, for `check`.
    Capture {
        /// How many accounts to read.
        #[arg(long, default_value_t = 300)]
        accounts: usize,
        /// How many markets to look for active accounts in.
        #[arg(long, default_value_t = 60)]
        markets: usize,
        /// Picks a different sample of the markets and active accounts.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// A JSON array of addresses to leave out, such as an earlier sample.
        #[arg(long)]
        exclude: Option<PathBuf>,
        #[arg(long, default_value = "tmp/risk/capture.json")]
        out: PathBuf,
    },
    /// Compare every figure in a capture. Offline.
    Check {
        capture: PathBuf,
        /// Also write each disagreement, without addresses, as JSON here.
        #[arg(long)]
        disagreements: Option<PathBuf>,
    },
    /// Find accounts liquidated against the accounts in a capture, and save
    /// their public histories for `replay`.
    Liquidated {
        capture: PathBuf,
        /// How many of the capture's accounts to search the fills of.
        #[arg(long, default_value_t = 40)]
        search: usize,
        /// A JSON array of addresses to leave out.
        #[arg(long)]
        exclude: Option<PathBuf>,
        #[arg(long, default_value = "tmp/risk/histories")]
        out_dir: PathBuf,
    },
    /// Follow live accounts and write down each liquidation call before its
    /// outcome is known. Safe to stop and restart.
    Watch(watch::WatchArgs),
    /// Score a `watch` log. Prints counts only, never an address. Offline.
    Score {
        #[arg(default_value = "tmp/risk/watch")]
        dir: PathBuf,
    },
    /// Rebuild balances from saved histories and compare past liquidations
    /// with the derived thresholds. Offline.
    Replay {
        histories: PathBuf,
        /// The capture whose margin schedules to use.
        #[arg(long)]
        capture: PathBuf,
        /// Also write each event, without addresses, as JSON here.
        #[arg(long)]
        events: Option<PathBuf>,
    },
}

/// A client that paces itself to the venue's rate limit.
struct Info {
    http: reqwest::Client,
    /// When the next request may go out.
    next: Instant,
}

/// How far behind the pace may fall before the unused part is lost. Without it,
/// a recorder that waited out an outage would then send a burst.
const MAX_CREDIT: Duration = Duration::from_secs(2);

/// Requests the venue has refused for coming too fast. The pace should keep
/// this at zero, but the allowance is per IP address, and that can be shared.
static REFUSED: AtomicU64 = AtomicU64::new(0);

impl Info {
    fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
            next: Instant::now(),
        }
    }

    /// Wait until `weight` more requests fit the pace, and count them.
    async fn pace(&mut self, weight: u64) {
        let now = Instant::now();
        if self.next > now {
            tokio::time::sleep(self.next - now).await;
        }
        let earliest = now.checked_sub(MAX_CREDIT).unwrap_or(now);
        self.next =
            self.next.max(earliest) + Duration::from_millis(weight * 60_000 / WEIGHT_PER_MINUTE);
    }

    async fn get<T: DeserializeOwned>(&mut self, body: Value, weight: u64) -> Result<T> {
        self.pace(weight).await;
        post(self.http.clone(), body).await
    }

    /// The main exchange (`""`) and every builder-deployed one.
    async fn exchanges(&mut self) -> Result<BTreeMap<String, Meta>> {
        let listed: Vec<Option<Value>> = self.get(json!({"type": "perpDexs"}), 20).await?;
        let mut names = vec![String::new()];
        names.extend(
            listed
                .iter()
                .flatten()
                .filter_map(|dex| dex["name"].as_str().map(str::to_owned)),
        );
        let mut out = BTreeMap::new();
        for name in names {
            let meta = self.get(json!({"type": "meta", "dex": name}), 20).await?;
            out.insert(name, meta);
        }
        Ok(out)
    }

    async fn account(&mut self, address: &str, exchanges: &[String]) -> Result<AccountCapture> {
        let mode = self
            .get(json!({"type": "userAbstraction", "user": address}), 20)
            .await?;
        self.state(address, mode, exchanges).await
    }

    /// Positions and balances, read together: a unified account's figures span
    /// every exchange, and marks move between requests sent one after another.
    async fn state(
        &mut self,
        address: &str,
        mode: AccountMode,
        exchanges: &[String],
    ) -> Result<AccountCapture> {
        self.pace(2 * (exchanges.len() as u64 + 1)).await;
        let spot = tokio::spawn(post(
            self.http.clone(),
            json!({"type": "spotClearinghouseState", "user": address}),
        ));
        let states: Vec<_> = exchanges
            .iter()
            .map(|name| {
                let body = json!({"type": "clearinghouseState", "user": address, "dex": name});
                (name, tokio::spawn(post(self.http.clone(), body)))
            })
            .collect();
        let mut perp = BTreeMap::new();
        for (name, state) in states {
            perp.insert(name.clone(), state.await??);
        }
        Ok(AccountCapture {
            id: address.to_owned(),
            mode,
            perp,
            spot: spot.await??,
        })
    }

    async fn history(&mut self, address: &str) -> Result<AccountHistory> {
        let fills: Vec<Value> = self
            .get(json!({"type": "userFills", "user": address}), 120)
            .await?;
        let mode = self
            .get(json!({"type": "userAbstraction", "user": address}), 20)
            .await?;
        let mut history = AccountHistory {
            user: address.to_owned(),
            mode,
            fills: None,
            ledger: Vec::new(),
            funding: Vec::new(),
            perp: None,
            spot: Default::default(),
        };
        if fills.len() >= FILLS_PAGE {
            return Ok(history);
        }
        history.fills = Some(serde_json::from_value(Value::Array(fills)).context("userFills")?);
        history.ledger = self.range("userNonFundingLedgerUpdates", address).await?;
        history.funding = self.range("userFunding", address).await?;
        history.perp = Some(
            self.get(json!({"type": "clearinghouseState", "user": address}), 2)
                .await?,
        );
        history.spot = self
            .get(
                json!({"type": "spotClearinghouseState", "user": address}),
                2,
            )
            .await?;
        Ok(history)
    }

    /// Every page of a time-ranged endpoint. Pages overlap by one timestamp,
    /// so entries that share it are neither lost nor counted twice.
    async fn range<T: DeserializeOwned>(&mut self, kind: &str, address: &str) -> Result<Vec<T>> {
        let mut all: Vec<Value> = Vec::new();
        let mut start = 0u64;
        loop {
            let page: Vec<Value> = self
                .get(
                    json!({"type": kind, "user": address, "startTime": start}),
                    40,
                )
                .await?;
            let full = page.len() >= RANGE_PAGE;
            let last = page.last().and_then(|entry| entry["time"].as_u64());
            all.retain(|entry| entry["time"].as_u64() != Some(start) || start == 0);
            all.extend(page);
            match last {
                Some(last) if full && last > start => start = last,
                _ => break,
            }
        }
        serde_json::from_value(Value::Array(all)).with_context(|| kind.to_owned())
    }
}

async fn post<T: DeserializeOwned>(http: reqwest::Client, body: Value) -> Result<T> {
    let kind = body["type"].as_str().unwrap_or("info").to_owned();
    for attempt in 0..7u32 {
        let response = http
            .post(INFO_URL)
            .timeout(Duration::from_secs(30))
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("{kind}: {}", e.without_url()))?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_millis(250 << attempt)).await;
            continue;
        }
        if !status.is_success() {
            bail!("{kind}: HTTP {status}");
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| anyhow!("{kind}: {}", e.without_url()))?;
        return serde_json::from_slice(&bytes)
            .with_context(|| format!("{kind}: unexpected response"));
    }
    bail!("{kind}: still rate limited after 7 attempts")
}

pub fn run(command: RiskCommand) -> Result<()> {
    match command {
        RiskCommand::Account { address } => crate::runtime()?.block_on(account(&address)),
        RiskCommand::Capture {
            accounts,
            markets,
            seed,
            exclude,
            out,
        } => crate::runtime()?.block_on(capture(accounts, markets, seed, exclude.as_deref(), &out)),
        RiskCommand::Check {
            capture,
            disagreements,
        } => check_capture(&capture, disagreements.as_deref()),
        RiskCommand::Liquidated {
            capture,
            search,
            exclude,
            out_dir,
        } => crate::runtime()?.block_on(liquidated(&capture, search, exclude.as_deref(), &out_dir)),
        RiskCommand::Watch(args) => crate::runtime()?.block_on(watch::watch(args)),
        RiskCommand::Score { dir } => watch::print_score(&dir),
        RiskCommand::Replay {
            histories,
            capture,
            events,
        } => replay_all(&histories, &capture, events.as_deref()),
    }
}

fn now_ms() -> Result<u64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(u64::try_from(elapsed.as_millis())?)
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
}

fn write<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, serde_json::to_vec(value)?)
        .with_context(|| format!("writing {}", path.display()))
}

fn excluded(path: Option<&Path>) -> Result<BTreeSet<String>> {
    path.map_or_else(|| Ok(BTreeSet::new()), read)
}

/// A reproducible shuffle: order names by a hash of seed and name.
fn sample(names: BTreeSet<String>, seed: u64, count: usize) -> Vec<String> {
    let mut keyed: Vec<(String, String)> = names
        .into_iter()
        .map(|name| {
            let key = content_id_bytes(format!("{seed}:{name}").as_bytes());
            (key.to_string(), name)
        })
        .collect();
    keyed.sort();
    keyed
        .into_iter()
        .take(count)
        .map(|(_, name)| name)
        .collect()
}

async fn account(address: &str) -> Result<()> {
    let mut info = Info::new();
    let exchanges = info.exchanges().await?;
    let names: Vec<String> = exchanges.keys().cloned().collect();
    let account = info.account(address, &names).await?;
    let checked = check(
        &account,
        &Markets::new(exchanges.values()),
        &content_id(&account)?,
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "mode": account.mode,
            "comparisons": checked.comparisons,
            "refusals": checked.refusals.iter().map(|r| r.display_line()).collect::<Vec<_>>(),
        }))?
    );
    Ok(())
}

async fn capture(
    count: usize,
    markets: usize,
    seed: u64,
    exclude: Option<&Path>,
    out: &Path,
) -> Result<()> {
    let exclude = excluded(exclude)?;
    let mut info = Info::new();
    let exchanges = info.exchanges().await?;
    let mut active: BTreeSet<String> = BTreeSet::new();
    let open_markets: BTreeSet<String> = exchanges
        .values()
        .flat_map(|meta| &meta.universe)
        .filter(|market| !market.is_delisted)
        .map(|market| market.name.clone())
        .collect();
    for market in sample(open_markets, seed, markets) {
        let trades: Vec<Value> = info
            .get(json!({"type": "recentTrades", "coin": market}), 20)
            .await?;
        for trade in &trades {
            for user in trade["users"].as_array().into_iter().flatten() {
                if let Some(user) = user.as_str().filter(|u| !exclude.contains(*u)) {
                    active.insert(user.to_owned());
                }
            }
        }
    }
    eprintln!("{} active accounts not excluded", active.len());
    let names: Vec<String> = exchanges.keys().cloned().collect();
    let mut accounts = Vec::new();
    // One unreadable account must not lose a long capture. It is reported, so
    // a gap in the sample is never silent.
    let mut unreadable = 0usize;
    for address in sample(active, seed, count) {
        match info.account(&address, &names).await {
            Ok(account) => accounts.push(account),
            Err(error) => {
                unreadable += 1;
                eprintln!("account skipped: {error:#}");
            }
        }
    }
    let capture = Capture {
        taken_at_ms: now_ms()?,
        exchanges,
        accounts,
    };
    write(out, &capture)?;
    println!(
        "wrote {} accounts ({unreadable} unreadable) to {}",
        capture.accounts.len(),
        out.display()
    );
    Ok(())
}

fn check_capture(path: &Path, disagreements: Option<&Path>) -> Result<()> {
    let capture: Capture = read(path)?;
    let snapshot = content_id(&capture)?;
    let markets = Markets::new(capture.exchanges.values());
    let mut by_mode: BTreeMap<_, Summary> = BTreeMap::new();
    let mut rows = Vec::new();
    for (index, account) in capture.accounts.iter().enumerate() {
        let checked = check(account, &markets, &snapshot);
        by_mode.entry(account.mode).or_default().add(&checked);
        if checked.refusals.is_empty() {
            for comparison in checked.comparisons.iter().filter(|c| !c.agreement.agrees()) {
                rows.push(json!({
                    "account": index, "mode": account.mode, "comparison": comparison,
                }));
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "capture": snapshot,
            "taken_at_ms": capture.taken_at_ms,
            "accounts_read": capture.accounts.len(),
            "by_mode": by_mode,
        }))?
    );
    if let Some(path) = disagreements {
        write(path, &rows)?;
    }
    Ok(())
}

async fn liquidated(
    capture: &Path,
    search: usize,
    exclude: Option<&Path>,
    out_dir: &Path,
) -> Result<()> {
    let capture: Capture = read(capture)?;
    let exclude = excluded(exclude)?;
    let mut info = Info::new();
    let mut found: BTreeSet<String> = BTreeSet::new();
    // Accounts with the most positions trade the most, and so take the other
    // side of the most liquidations.
    let mut makers: Vec<&AccountCapture> = capture.accounts.iter().collect();
    makers.sort_by_key(|account| {
        let positions: usize = account.perp.values().map(|s| s.asset_positions.len()).sum();
        std::cmp::Reverse(positions)
    });
    for maker in makers.into_iter().take(search) {
        let fills: Vec<Value> = info
            .get(json!({"type": "userFills", "user": maker.id}), 120)
            .await?;
        found.extend(
            fills
                .iter()
                .filter_map(|fill| fill["liquidation"]["liquidatedUser"].as_str())
                .filter(|user| !exclude.contains(*user))
                .map(str::to_owned),
        );
    }
    eprintln!("{} liquidated accounts not excluded", found.len());
    let mut unreadable = 0usize;
    for (index, address) in found.iter().enumerate() {
        match info.history(address).await {
            Ok(history) => write(&out_dir.join(format!("{index:04}.json")), &history)?,
            Err(error) => {
                unreadable += 1;
                eprintln!("history skipped: {error:#}");
            }
        }
    }
    println!(
        "wrote {} histories ({unreadable} unreadable) to {}",
        found.len() - unreadable,
        out_dir.display()
    );
    Ok(())
}

fn replay_all(histories: &Path, capture: &Path, events: Option<&Path>) -> Result<()> {
    let capture: Capture = read(capture)?;
    let markets = Markets::new(capture.exchanges.values());
    let mut paths: Vec<PathBuf> = std::fs::read_dir(histories)
        .with_context(|| format!("reading {}", histories.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<_>>()?;
    paths.sort();

    let mut refused: BTreeMap<HistoryRefusal, usize> = BTreeMap::new();
    let mut rows = Vec::new();
    let (mut used, mut multiple, mut no_threshold) = (0usize, 0usize, 0usize);
    for (index, path) in paths.iter().enumerate() {
        match replay(&read::<AccountHistory>(path)?, &markets) {
            Err(reason) => *refused.entry(reason).or_default() += 1,
            Ok(result) => {
                used += 1;
                multiple += result.skipped_multiple_positions;
                no_threshold += result.skipped_no_threshold;
                rows.extend(result.events.into_iter().map(|event| (index, event)));
            }
        }
    }
    let count = |test: &dyn Fn(f64) -> bool| rows.iter().filter(|(_, e)| test(e.gap_pct)).count();
    let accounts: BTreeSet<usize> = rows.iter().map(|(index, _)| *index).collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "histories": paths.len(),
            "refused": refused,
            "reconciled": used,
            "skipped_multiple_positions": multiple,
            "skipped_no_threshold": no_threshold,
            "events": rows.len(),
            "accounts_with_events": accounts.len(),
            "mark_vs_threshold": {
                "past_by_over_1pct": count(&|g| g < -1.0),
                "past_by_0.25_to_1pct": count(&|g| (-1.0..-0.25).contains(&g)),
                "within_0.25pct": count(&|g| (-0.25..=0.25).contains(&g)),
                "before_by_0.25_to_1pct": count(&|g| g > 0.25 && g <= 1.0),
                "before_by_over_1pct": count(&|g| g > 1.0),
            },
        }))?
    );
    if let Some(path) = events {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(index, event)| json!({"account": index, "event": event}))
            .collect();
        write(path, &rows)?;
    }
    Ok(())
}
