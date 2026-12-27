//! `paralens twins`: follow Ethereum and publish address poisoning as static
//! JSON.
//!
//! Output is plain files, so any web server can carry any amount of traffic:
//!
//! - `live.json`: the last hour block by block, 24-hour totals, recent traps;
//! - `w/<abc>.json`: every baited wallet whose address starts with `0xabc`. A
//!   browser asks for one of 4,096 files, so the server never learns which
//!   wallet it is checking.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alloy_primitives::{Address, B256, U256};
use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Subcommand};
use paralens_twins::{BlockReport, Detector, Kind, Loss, Transfer, Trap};
use serde::Serialize;
use serde_json::{json, Value};

use crate::rpc::Client;

const TRANSFER: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";
const CHAIN: u64 = 1;
const BLOCK_SECONDS: u64 = 12;
/// Blocks in the live chart: one hour.
const SERIES_BLOCKS: usize = 300;
const RECENT: usize = 40;
const LARGEST: usize = 24;
const MAX_TWINS_PER_WALLET: usize = 60;
const MAX_LOSSES: usize = 500;
/// Largest runtime code that still counts as someone's wallet: plain accounts
/// (0), EIP-7702 delegations (23) and proxy wallets such as Safe (171). Bigger
/// code is an automated contract, which never copies an address from a screen.
/// Uniswap v4 hooks, for one, share their last characters by design.
const MAX_WALLET_CODE: u64 = 300;
/// Addresses per code-size call.
const CODE_BATCH: usize = 500;
/// Blocks screened together during backfill: about one code-size batch, so
/// slow round trips to a public endpoint don't set the pace.
const SCREEN_BLOCKS: usize = 60;
/// Public endpoints now and then accept a request and never answer it. Reads
/// normally take under a second, so give up early and ask the next endpoint.
const PATIENCE: Duration = Duration::from_secs(6);

async fn in_time<T>(read: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(PATIENCE, read)
        .await
        .unwrap_or_else(|_| Err(anyhow!("no answer in {} s", PATIENCE.as_secs())))
}

#[derive(Subcommand)]
pub enum TwinsCommand {
    /// Backfill a window, then follow the chain and rewrite the files per block.
    Follow(FollowArgs),
}

#[derive(Args)]
pub struct FollowArgs {
    /// Directory to write into; served as static files.
    #[arg(long, env = "PARALENS_TWINS_OUT")]
    out: PathBuf,
    /// Ethereum endpoints, comma-separated. Reads rotate on failure.
    #[arg(long, env = "TWINS_RPC_URLS", hide_env_values = true)]
    rpc_urls: Option<String>,
    /// How far back a payment can be copied, in blocks (7200 = one day).
    #[arg(long, default_value_t = 7200)]
    window: u64,
    /// Blocks per `eth_getLogs` during backfill.
    #[arg(long, default_value_t = 5)]
    step: u64,
    /// Parallel requests during backfill.
    #[arg(long, default_value_t = 3)]
    concurrency: usize,
    /// Blocks to stay behind the head, so a one-block reorg is never published.
    #[arg(long, default_value_t = 1)]
    confirmations: u64,
    /// Stop after the backfill.
    #[arg(long)]
    once: bool,
}

pub fn run(command: TwinsCommand) -> Result<()> {
    let TwinsCommand::Follow(args) = command;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(follow(args))
}

type Blocks = BTreeMap<u64, (u64, Vec<Transfer>)>;

struct Source {
    clients: Vec<Client>,
}

impl Source {
    async fn connect(args: &FollowArgs) -> Result<Self> {
        let urls = args
            .rpc_urls
            .clone()
            .or_else(|| std::env::var("ETH_RPC_URL").ok())
            .context("set TWINS_RPC_URLS or ETH_RPC_URL")?;
        let mut clients = Vec::new();
        for url in urls.split(',').map(str::trim).filter(|u| !u.is_empty()) {
            let client = Client::new(url.to_owned());
            // Only an endpoint that reports the right chain is ever read; one
            // that is down must not keep the others from serving.
            match client.expect_chain(CHAIN).await {
                Ok(()) => clients.push(client),
                Err(e) => tracing::warn!(error = %e, "skipping an RPC endpoint"),
            }
        }
        if clients.is_empty() {
            bail!("no usable Ethereum RPC endpoint");
        }
        Ok(Self { clients })
    }

    async fn head(&self) -> Result<u64> {
        let mut last = anyhow!("no endpoint");
        for client in &self.clients {
            match in_time(client.block_number()).await {
                Ok(n) => return Ok(n),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    async fn retry<'a, T, F>(&'a self, call: impl Fn(&'a Client) -> F) -> Result<T>
    where
        F: std::future::Future<Output = Result<T>>,
    {
        let mut last = anyhow!("no attempt");
        for attempt in 0..6 {
            match in_time(call(&self.clients[attempt % self.clients.len()])).await {
                Ok(value) => return Ok(value),
                Err(e) => last = e,
            }
            tracing::debug!(attempt, error = %format!("{last:#}"), "retrying a call");
            tokio::time::sleep(Duration::from_millis(400 << attempt)).await;
        }
        Err(last)
    }

    /// Every ERC-20 transfer in `from..=to`, with each block's own timestamp.
    async fn blocks(&self, from: u64, to: u64) -> Result<Blocks> {
        const ATTEMPTS: usize = 7;
        let mut last = anyhow!("no attempt");
        for attempt in 0..ATTEMPTS {
            let client = &self.clients[(from as usize + attempt) % self.clients.len()];
            match in_time(read_blocks(client, from, to, attempt + 2 >= ATTEMPTS)).await {
                Ok(blocks) => return Ok(blocks),
                Err(e) => last = e,
            }
            tracing::debug!(attempt, from, to, error = %format!("{last:#}"), "retrying a read");
            tokio::time::sleep(Duration::from_millis(500 << attempt.min(4))).await;
        }
        Err(last.context(format!("blocks {from}..={to}")))
    }
}

/// Drops what the ledger rules alone get wrong.
#[derive(Default)]
struct Screen {
    is_wallet: HashMap<Address, bool>,
}

impl Screen {
    async fn apply(&mut self, source: &Source, reports: &mut [BlockReport]) -> Result<()> {
        let unknown: BTreeSet<Address> = reports
            .iter()
            .flat_map(|r| {
                let traps = r.traps.iter().map(|t| t.wallet);
                traps.chain(r.losses.iter().map(|l| l.wallet))
            })
            .filter(|a| !self.is_wallet.contains_key(a))
            .collect();
        let unknown: Vec<Address> = unknown.into_iter().collect();
        for batch in unknown.chunks(CODE_BATCH) {
            let sizes = source.retry(|c| c.code_sizes(batch)).await?;
            let small = sizes.iter().map(|size| *size <= MAX_WALLET_CODE);
            self.is_wallet.extend(batch.iter().copied().zip(small));
        }
        for report in reports {
            report.traps.retain(|t| self.is_wallet[&t.wallet]);
            let mut losses = Vec::new();
            for loss in report.losses.drain(..) {
                // Only the wallet's own direct transfer shows its owner sent
                // the money there. Swaps and routers don't count.
                let (from, to) = source.retry(|c| c.sender_and_target(loss.tx)).await?;
                if from == loss.wallet && to == Some(loss.token) {
                    losses.push(loss);
                }
            }
            report.losses = losses;
        }
        Ok(())
    }
}

async fn read_blocks(client: &Client, from: u64, to: u64, accept_empty: bool) -> Result<Blocks> {
    let logs = client.transfer_logs(from, to, TRANSFER).await?;
    let mut blocks = Blocks::new();
    for log in &logs {
        let block = quantity(log, "blockNumber")?;
        let time = quantity(log, "blockTimestamp")?;
        let entry = blocks.entry(block).or_insert_with(|| (time, Vec::new()));
        entry.1.extend(parse_transfer(log)?);
    }
    for block in from..=to {
        if blocks.contains_key(&block) {
            continue;
        }
        // A lagging node answers "no logs" for a block it hasn't seen. Only
        // believe an empty answer when the block itself agrees.
        let (time, has_logs) = client.block_header(block).await?;
        if has_logs && !accept_empty {
            bail!("block {block} has logs but none were returned");
        }
        blocks.insert(block, (time, Vec::new()));
    }
    Ok(blocks)
}

fn quantity(log: &Value, field: &str) -> Result<u64> {
    let text = log[field]
        .as_str()
        .with_context(|| format!("log without {field}"))?;
    u64::from_str_radix(text.trim_start_matches("0x"), 16).with_context(|| format!("bad {field}"))
}

/// `None` for ERC-721 (four topics) and malformed events.
fn parse_transfer(log: &Value) -> Result<Option<Transfer>> {
    let topics = log["topics"].as_array().context("log without topics")?;
    if topics.len() != 3 {
        return Ok(None);
    }
    let address = |v: &Value| -> Result<Address> {
        let word: B256 = v.as_str().context("bad topic")?.parse()?;
        Ok(Address::from_word(word))
    };
    let data = log["data"].as_str().unwrap_or("0x");
    let Ok(value) = U256::from_str_radix(data.trim_start_matches("0x"), 16) else {
        return Ok(None);
    };
    Ok(Some(Transfer {
        log_index: u32::try_from(quantity(log, "logIndex")?)?,
        tx: log["transactionHash"].as_str().context("no tx")?.parse()?,
        token: log["address"].as_str().context("no address")?.parse()?,
        from: address(&topics[1])?,
        to: address(&topics[2])?,
        value,
    }))
}

async fn follow(args: FollowArgs) -> Result<()> {
    fs::create_dir_all(args.out.join("w")).context("create output directory")?;
    let source = Arc::new(Source::connect(&args).await?);
    let mut detector = Detector::new(args.window);
    let mut screen = Screen::default();
    let mut board = Board::new(args.window, load_losses(&args.out));

    let head = source.head().await?.saturating_sub(args.confirmations);
    let mut next = head.saturating_sub(args.window);
    // Backfill in order, keeping `concurrency` reads in flight.
    let mut in_flight = VecDeque::new();
    let mut cursor = next;
    let mut done = 0u64;
    let mut unscreened = Vec::new();
    while cursor <= head || !in_flight.is_empty() {
        while cursor <= head && in_flight.len() < args.concurrency.max(1) {
            let to = (cursor + args.step.max(1) - 1).min(head);
            let (source, from) = (Arc::clone(&source), cursor);
            in_flight.push_back(tokio::spawn(async move { source.blocks(from, to).await }));
            cursor = to + 1;
        }
        if let Some(read) = in_flight.pop_front() {
            for (block, (time, mut transfers)) in read.await?? {
                unscreened.push(detector.apply(block, time, &mut transfers));
                next = block + 1;
                done += 1;
            }
            let finished = cursor > head && in_flight.is_empty();
            if unscreened.len() >= SCREEN_BLOCKS || finished {
                screen.apply(&source, &mut unscreened).await?;
                unscreened.drain(..).for_each(|r| board.add(r));
            }
            if done % 300 < args.step {
                tracing::info!(done, of = args.window, "twins backfill");
            }
        }
    }
    board.write_all(&args.out)?;
    tracing::info!(next, tracked = detector.tracked_payments(), "twins ready");
    if args.once {
        return Ok(());
    }

    let mut last_full = SystemTime::now();
    loop {
        // Sleep until the next block should exist, then ask.
        let due = board.last_time() + BLOCK_SECONDS * (1 + args.confirmations) + 1;
        tokio::time::sleep(Duration::from_secs(due.saturating_sub(now()).clamp(2, 12))).await;
        let head = match source.head().await {
            Ok(head) => head.saturating_sub(args.confirmations),
            Err(e) => {
                tracing::warn!("{e:#}");
                continue;
            }
        };
        if head < next {
            continue;
        }
        let to = head.min(next + args.step.max(1) - 1);
        let blocks = match source.blocks(next, to).await {
            Ok(blocks) => blocks,
            Err(e) => {
                tracing::warn!("{e:#}");
                continue;
            }
        };
        let mut reports = Vec::new();
        for (block, (time, mut transfers)) in blocks {
            reports.push(detector.apply(block, time, &mut transfers));
            next = block + 1;
        }
        // The blocks are already applied, so failing here must not skip them:
        // stop, and let the supervisor restart into a clean backfill.
        screen.apply(&source, &mut reports).await?;
        let mut touched = BTreeSet::new();
        for report in reports {
            touched.extend(report.traps.iter().map(|t| shard(&t.wallet)));
            board.add(report);
        }
        if last_full.elapsed().unwrap_or_default() > Duration::from_secs(1800) {
            board.write_all(&args.out)?;
            last_full = SystemTime::now();
        } else {
            board.write_shards(&args.out, &touched)?;
            board.write_live(&args.out)?;
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// One twin planted against one wallet.
#[derive(Debug, Clone, Serialize)]
struct Plant {
    twin: Address,
    original: Address,
    kind: Kind,
    /// How many forged transfers carried this twin.
    count: u32,
    #[serde(rename = "first")]
    first_time: u64,
    #[serde(rename = "last")]
    last_time: u64,
    tx: B256,
    paid_micros: u64,
    paid_time: u64,
    paid_tx: B256,
}

#[derive(Debug, Clone, Copy)]
struct Bar {
    block: u64,
    time: u64,
    payments: u32,
    traps: u32,
}

/// Everything the page shows, over the window.
struct Board {
    window: u64,
    bars: VecDeque<Bar>,
    wallets: HashMap<Address, Vec<Plant>>,
    recent: VecDeque<Trap>,
    losses: Vec<Value>,
    kinds: VecDeque<[u32; 3]>,
}

impl Board {
    fn new(window: u64, losses: Vec<Value>) -> Self {
        Self {
            window,
            bars: VecDeque::new(),
            wallets: HashMap::new(),
            recent: VecDeque::new(),
            losses,
            kinds: VecDeque::new(),
        }
    }

    fn last_time(&self) -> u64 {
        self.bars.back().map_or(0, |b| b.time)
    }

    fn add(&mut self, report: BlockReport) {
        let mut kinds = [0u32; 3];
        for trap in &report.traps {
            kinds[trap.kind as usize] += 1;
            self.plant(trap);
        }
        self.kinds.push_back(kinds);
        self.bars.push_back(Bar {
            block: report.block,
            time: report.time,
            payments: report.payments,
            traps: report.traps.len() as u32,
        });
        while self.bars.len() as u64 > self.window {
            self.bars.pop_front();
            self.kinds.pop_front();
        }
        for loss in &report.losses {
            self.lose(loss);
        }
        // The most valuable targets of each block, one line per wallet.
        let mut traps = report.traps;
        traps.sort_by_key(|t| std::cmp::Reverse(t.paid.micros));
        let mut seen = HashSet::new();
        for trap in traps.into_iter().filter(|t| seen.insert(t.wallet)).take(6) {
            self.recent.push_front(trap);
        }
        self.recent.truncate(RECENT);
        if report.block.is_multiple_of(300) {
            let cutoff = self.bars.front().map_or(0, |b| b.time);
            self.wallets.retain(|_, plants| {
                plants.retain(|p| p.last_time >= cutoff);
                !plants.is_empty()
            });
        }
    }

    fn plant(&mut self, trap: &Trap) {
        let plants = self.wallets.entry(trap.wallet).or_default();
        if let Some(known) = plants.iter_mut().find(|p| p.twin == trap.twin) {
            known.count += 1;
            known.last_time = trap.time;
            return;
        }
        if plants.len() >= MAX_TWINS_PER_WALLET {
            plants.remove(0);
        }
        plants.push(Plant {
            twin: trap.twin,
            original: trap.paid.to,
            kind: trap.kind,
            count: 1,
            first_time: trap.time,
            last_time: trap.time,
            tx: trap.tx,
            paid_micros: trap.paid.micros,
            paid_time: trap.paid.time,
            paid_tx: trap.paid.tx,
        });
    }

    fn lose(&mut self, loss: &Loss) {
        let tx = json!(loss.tx);
        let value = json!(loss);
        // A restart replays the window; don't record the same payment twice.
        if self
            .losses
            .iter()
            .any(|l| l["tx"] == tx && l["twin"] == value["twin"])
        {
            return;
        }
        self.losses.push(value);
        if self.losses.len() > MAX_LOSSES {
            self.losses.remove(0);
        }
    }

    fn live(&self) -> Value {
        let cutoff = self.bars.front().map_or(0, |b| b.time);
        let mut delays = Vec::new();
        let (mut wallets, mut twins) = (0u64, HashSet::new());
        let mut largest: Vec<(&Address, &Plant)> = Vec::new();
        // Many twins copy one payment; count its value once.
        let mut copied = HashMap::new();
        for (wallet, plants) in &self.wallets {
            let mut fresh = plants.iter().filter(|p| p.last_time >= cutoff).peekable();
            wallets += u64::from(fresh.peek().is_some());
            for plant in fresh {
                twins.insert(plant.twin);
                copied.insert((plant.paid_tx, plant.original), plant.paid_micros);
                delays.push(plant.first_time.saturating_sub(plant.paid_time));
                largest.push((wallet, plant));
            }
        }
        delays.sort_unstable();
        largest.sort_by(|a, b| {
            (b.1.paid_micros, b.1.first_time, b.1.twin).cmp(&(
                a.1.paid_micros,
                a.1.first_time,
                a.1.twin,
            ))
        });
        let mut seen = HashSet::new();
        largest.retain(|(wallet, _)| seen.insert(**wallet));
        largest.truncate(LARGEST);
        let kinds = self.kinds.iter().fold([0u64; 3], |mut sum, k| {
            for (total, n) in sum.iter_mut().zip(k) {
                *total += u64::from(*n);
            }
            sum
        });
        let skip = self.bars.len().saturating_sub(SERIES_BLOCKS);
        json!({
            "version": paralens_twins::VERSION,
            "chain": CHAIN,
            "written": now(),
            "block": self.bars.back().map(|b| b.block),
            "time": self.last_time(),
            "window": {
                "blocks": self.bars.len(),
                "from": cutoff,
                "payments": self.bars.iter().map(|b| u64::from(b.payments)).sum::<u64>(),
                "traps": self.bars.iter().map(|b| u64::from(b.traps)).sum::<u64>(),
                "wallets": wallets,
                "twins": twins.len(),
                "copied_payments": copied.len(),
                "copied_micros": copied.values().sum::<u64>(),
                "median_delay": delays.get(delays.len() / 2),
                "under_minute": delays.partition_point(|d| *d <= 60),
                "pairs": delays.len(),
                "other_token": kinds[0],
                "zero_value": kinds[1],
                "dust": kinds[2],
            },
            "bars": self.bars.iter().skip(skip)
                .map(|b| (b.block, b.time, b.payments, b.traps)).collect::<Vec<_>>(),
            "recent": self.recent,
            "largest": largest.iter().map(|(wallet, p)| {
                let mut row = json!(p);
                row["wallet"] = json!(wallet);
                row
            }).collect::<Vec<_>>(),
            "losses": self.losses.iter().rev().take(30).collect::<Vec<_>>(),
        })
    }

    fn write_live(&self, out: &Path) -> Result<()> {
        write(&out.join("losses.json"), &json!(self.losses))?;
        write(&out.join("live.json"), &self.live())
    }

    fn write_shards(&self, out: &Path, shards: &BTreeSet<String>) -> Result<()> {
        let mut files: BTreeMap<&str, BTreeMap<&Address, &Vec<Plant>>> = shards
            .iter()
            .map(|s| (s.as_str(), BTreeMap::new()))
            .collect();
        for (wallet, plants) in &self.wallets {
            if let Some(file) = files.get_mut(shard(wallet).as_str()) {
                file.insert(wallet, plants);
            }
        }
        for (name, wallets) in files {
            write(&out.join("w").join(format!("{name}.json")), &wallets)?;
        }
        Ok(())
    }

    /// Every shard, including empty ones, so an unknown wallet is a 200.
    fn write_all(&self, out: &Path) -> Result<()> {
        let all = (0..4096).map(|i| format!("{i:03x}")).collect();
        self.write_shards(out, &all)?;
        self.write_live(out)
    }
}

/// The first three hex characters of an address.
fn shard(wallet: &Address) -> String {
    format!("{:02x}{:x}", wallet[0], wallet[1] >> 4)
}

fn load_losses(out: &Path) -> Vec<Value> {
    fs::read(out.join("losses.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Readers never see a half-written file.
fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value)?).context("write output")?;
    fs::rename(&tmp, path).context("publish output")
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn a_silent_endpoint_is_given_up_on() {
        assert!(super::in_time(std::future::pending::<anyhow::Result<()>>())
            .await
            .is_err());
        assert_eq!(super::in_time(async { Ok(7) }).await.unwrap(), 7);
    }

    use super::*;
    use alloy_primitives::address;
    use paralens_twins::USDT;

    const WALLET: Address = address!("45f329ff834a84fccea2319f91e1993540b22a2a");
    const PAYEE: Address = address!("0a9100ff165d3dab0c6172a7a2ad06b2e7ca09a0");
    const TWIN: Address = address!("0a9f90c94ce3359eba23d7f441dad6e250ca09a0");

    fn transfer(i: u32, from: Address, to: Address, value: u64) -> Transfer {
        Transfer {
            log_index: i,
            tx: B256::with_last_byte(i as u8),
            token: USDT,
            from,
            to,
            value: U256::from(value),
        }
    }

    #[test]
    fn logs_parse_and_nfts_are_skipped() {
        let mut log = json!({
            "address": USDT, "logIndex": "0x2", "transactionHash": B256::ZERO,
            "blockNumber": "0x1", "blockTimestamp": "0xc",
            "topics": [TRANSFER, WALLET.into_word(), PAYEE.into_word()],
            "data": "0x00000000000000000000000000000000000000000000000000000000000f4240",
        });
        let parsed = parse_transfer(&log).unwrap().unwrap();
        assert_eq!(
            (parsed.from, parsed.to, parsed.value),
            (WALLET, PAYEE, U256::from(1_000_000))
        );
        log["topics"]
            .as_array_mut()
            .unwrap()
            .push(json!(B256::ZERO));
        assert_eq!(parse_transfer(&log).unwrap(), None);
    }

    #[test]
    fn published_files_carry_the_trap_and_the_loss_once() {
        let dir = std::env::temp_dir().join(format!("paralens-twins-{}", std::process::id()));
        fs::create_dir_all(dir.join("w")).unwrap();
        let mut detector = Detector::new(7200);
        let mut board = Board::new(7200, Vec::new());
        for (block, t) in [
            (1, transfer(1, WALLET, PAYEE, 5_000_000)),
            (2, transfer(2, TWIN, WALLET, 0)),
            (3, transfer(3, TWIN, WALLET, 0)),
            (4, transfer(4, WALLET, TWIN, 7_000_000)),
        ] {
            board.add(detector.apply(block, block * 12, &mut [t]));
        }
        let live = board.live();
        let window = &live["window"];
        assert_eq!(
            (&window["traps"], &window["wallets"], &window["twins"]),
            (&json!(2), &json!(1), &json!(1))
        );
        assert_eq!(window["median_delay"], 12);
        assert_eq!(window["copied_micros"], 5_000_000);
        assert_eq!(live["losses"][0]["micros"], 7_000_000);

        board.write_all(&dir).unwrap();
        let shard: Value =
            serde_json::from_slice(&fs::read(dir.join("w/45f.json")).unwrap()).unwrap();
        assert_eq!(shard[WALLET.to_string().to_lowercase()][0]["count"], 2);
        assert_eq!(fs::read(dir.join("w/000.json")).unwrap(), b"{}");
        assert_eq!(load_losses(&dir).len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
