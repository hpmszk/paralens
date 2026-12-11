//! `incentives` — derive what an incentive campaign's spend actually bought.
//!
//! Merkl answers *who was rewarded, and for how much contribution*. This binary
//! answers what capital stood behind that contribution, and what the campaign
//! therefore cost per dollar of it.
//!
//! Subcommands:
//!   report   derive a campaign from the live Merkl API and chain state
//!   replay   re-seal a stored run and check its output hash still matches
//!   record   mint an offline test fixture from live data
//!   anchor   rebuild a holder's balance from Transfer logs and check it against
//!            on-chain reads (invariant I5)
//!   verify   reconstruct each recipient's share from events and compare it
//!            against what Merkl claimed
//!   program  manage the programs a sponsor's share link reads (see program.rs)
//!   push     copy a local file store into Postgres (`push --to pg`)
//!
//! Usage:
//!   incentives report --campaign <id> [--chain 1] [--out DIR] [--top 25] [--samples 5]
//!   incentives replay --run <run_id> [--out DIR]
//!   incentives record --campaign <id> --dir <fixture dir> [--chain 1]
//!   incentives anchor --token <addr> --holder <addr> --from <block> --to <block>
//!                     [--chain 1] [--samples 5]
//!   incentives verify --campaign <id> [--chain 1] [--top 10] [--samples 4]
//!
//! Note on `verify`: reconstructing a campaign window means scanning its whole
//! block range for `Transfer` logs. Public RPC tiers cap `eth_getLogs` hard —
//! Alchemy's free tier at 10 blocks, QuickNode's discover plan at 5 — so a
//! full-window run needs a provider with a wide range. `INCENTIVES_LOG_RANGE`
//! sets the per-request span.
//!
//! Environment:
//!   ETH_RPC_URL                chain RPC for state reads (report/record)
//!   MERKL_API_KEY              optional; raises rate limits
//!   PARALENS_DATA_DIR          snapshot archive + run store root
//!   PARALENS_STORAGE_BACKEND   local | s3 | r2 | supabase
//!   DATABASE_URL               optional Postgres run store

use std::path::PathBuf;

use anyhow::Context;
use paralens::reconstruction::ingestion::{ChainId, HyperSyncProvider};
use paralens_incentives::adapters::endpoints::{configuration_hint, rpc_url_for_chain};
use paralens_incentives::adapters::hypersync::HyperSyncReconstruction;
use paralens_incentives::adapters::rpc::RpcClient;
use paralens_incentives::adapters::uniswap_v4::{PricedToken, UniswapV4Reader};
use paralens_incentives::adapters::{leverage_reader_with, LiveChainAccess};
use paralens_incentives::campaign::rules::ScoringRules;
use paralens_incentives::merkl::archive::Archive;
use paralens_incentives::merkl::client::{HttpMerklClient, MerklClient};
use paralens_incentives::report::render::render;
use paralens_incentives::run::derive::{execute, ChainAccess, DeriveOptions};
use paralens_incentives::seal::Sealed;
use paralens_incentives::store::file::FileRunStore;
use paralens_incentives::store::pg::PgRunStore;
use paralens_incentives::store::{CohortStore, RunStore, VerifyStore};

mod program;

const USAGE: &str = "usage:\n  \
    incentives report --campaign <id> [--chain 1] [--out DIR] [--top 25] [--samples 5]\n  \
    incentives verify --campaign <id> [--chain 1] [--out DIR] [--top 10] [--samples 4]\n  \
    incentives cohort --campaign <id> [--chain 1] [--top 25] [--samples 4] [--window-samples 8] [--record DIR]\n  \
    incentives replay --run <run_id> [--out DIR]\n  \
    incentives record --campaign <id> --dir <fixture dir> [--chain 1]\n  \
    incentives anchor --token <addr> --holder <addr> --from <block> --to <block> \
[--chain 1] [--samples 5]\n  \
    incentives program <opportunities|add|set|rotate-key|list|remove> ...  (program --help)\n  \
    incentives push --to pg\n\n\
    verify scans the campaign window for Transfer logs; public RPC tiers cap\n\
    eth_getLogs hard (Alchemy free: 10 blocks, QuickNode discover: 5), so set\n\
    INCENTIVES_LOG_RANGE to your provider's limit.";

#[derive(Debug)]
enum Command {
    Report,
    Replay,
    Record,
    Anchor,
    VerifyCampaign,
    Cohort,
}

#[derive(Debug)]
struct Args {
    command: Command,
    campaign: Option<String>,
    run_id: Option<String>,
    chain: u64,
    /// Whether `--chain` was supplied. A campaign states its own chain, so an
    /// unsupplied flag defers to it; a supplied one is an assertion that must
    /// agree.
    chain_was_given: bool,
    out_dir: PathBuf,
    fixture_dir: Option<PathBuf>,
    top_recipients: usize,
    samples: usize,
    token: Option<String>,
    holder: Option<String>,
    from_block: Option<u64>,
    to_block: Option<u64>,
    /// Point reads per window when a cohort run samples lending positions.
    window_samples: usize,
    /// Freeze a cohort run into a fixture directory.
    record_dir: Option<PathBuf>,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut it = std::env::args().skip(1);
    let command = match it.next().as_deref() {
        Some("report") => Command::Report,
        Some("replay") => Command::Replay,
        Some("record") => Command::Record,
        Some("anchor") => Command::Anchor,
        Some("verify") => Command::VerifyCampaign,
        Some("cohort") => Command::Cohort,
        Some("-h" | "--help") | None => {
            eprintln!("{USAGE}");
            std::process::exit(0);
        }
        Some(other) => anyhow::bail!("unknown subcommand: {other}"),
    };

    let mut campaign = None;
    let mut run_id = None;
    let mut chain = 1u64;
    let mut chain_was_given = false;
    let mut out_dir = PathBuf::from("tmp/incentives");
    let mut fixture_dir = None;
    let mut top_recipients = 25usize;
    let mut samples = 5usize;
    let mut token = None;
    let mut holder = None;
    let mut from_block = None;
    let mut to_block = None;
    let mut window_samples = paralens_incentives::run::cohort::DEFAULT_WINDOW_SAMPLES;
    let mut record_dir = None;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--campaign" => campaign = Some(it.next().context("--campaign needs a value")?),
            "--run" => run_id = Some(it.next().context("--run needs a value")?),
            "--chain" => {
                chain = it.next().context("--chain needs a value")?.parse()?;
                chain_was_given = true;
            }
            "--out" => out_dir = PathBuf::from(it.next().context("--out needs a value")?),
            "--dir" => fixture_dir = Some(PathBuf::from(it.next().context("--dir needs a value")?)),
            "--top" => top_recipients = it.next().context("--top needs a value")?.parse()?,
            "--samples" => samples = it.next().context("--samples needs a value")?.parse()?,
            "--token" => token = Some(it.next().context("--token needs a value")?),
            "--holder" => holder = Some(it.next().context("--holder needs a value")?),
            "--from" => from_block = Some(it.next().context("--from needs a value")?.parse()?),
            "--to" => to_block = Some(it.next().context("--to needs a value")?.parse()?),
            "--window-samples" => {
                window_samples = it
                    .next()
                    .context("--window-samples needs a value")?
                    .parse()?;
                anyhow::ensure!(window_samples > 0, "--window-samples must be at least 1");
            }
            "--record" => {
                record_dir = Some(PathBuf::from(it.next().context("--record needs a value")?));
            }
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }

    match command {
        Command::Report | Command::Record => {
            anyhow::ensure!(campaign.is_some(), "--campaign is required");
        }
        Command::Replay => anyhow::ensure!(run_id.is_some(), "--run is required"),
        Command::VerifyCampaign | Command::Cohort => {
            anyhow::ensure!(campaign.is_some(), "--campaign is required");
        }
        Command::Anchor => {
            anyhow::ensure!(token.is_some(), "--token is required");
            anyhow::ensure!(holder.is_some(), "--holder is required");
            anyhow::ensure!(from_block.is_some(), "--from is required");
            anyhow::ensure!(to_block.is_some(), "--to is required");
        }
    }
    if matches!(command, Command::Record) {
        anyhow::ensure!(fixture_dir.is_some(), "--dir is required for record");
    }

    Ok(Args {
        chain_was_given,
        command,
        campaign,
        run_id,
        chain,
        out_dir,
        fixture_dir,
        top_recipients,
        samples,
        token,
        holder,
        from_block,
        to_block,
        window_samples,
        record_dir,
    })
}

fn data_root() -> PathBuf {
    std::env::var("PARALENS_DATA_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from(".paralens_data"), PathBuf::from)
}

/// The cohort half of the same store.
///
/// Both backends implement both traits; this returns the second view rather
/// than a second connection.
async fn open_cohort_store(root: &PathBuf) -> anyhow::Result<Box<dyn CohortStore>> {
    match PgRunStore::from_env().await? {
        Some(store) => {
            eprintln!("[store] postgres");
            Ok(Box::new(store))
        }
        None => {
            eprintln!("[store] files under {}", root.display());
            Ok(Box::new(
                FileRunStore::open(root).context("open cohort store")?,
            ))
        }
    }
}

/// The verify half of the same store.
async fn open_verify_store(root: &PathBuf) -> anyhow::Result<Box<dyn VerifyStore>> {
    match PgRunStore::from_env().await? {
        Some(store) => {
            eprintln!("[store] postgres");
            Ok(Box::new(store))
        }
        None => {
            eprintln!("[store] files under {}", root.display());
            Ok(Box::new(FileRunStore::open(root).context("open store")?))
        }
    }
}

async fn open_store(root: &PathBuf) -> anyhow::Result<Box<dyn RunStore>> {
    match PgRunStore::from_env().await? {
        Some(store) => {
            eprintln!("[store] postgres");
            Ok(Box::new(store))
        }
        None => {
            eprintln!("[store] files under {}", root.display());
            Ok(Box::new(
                FileRunStore::open(root).context("open run store")?,
            ))
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    // Operator commands over the store take their own arguments.
    let mut raw = std::env::args().skip(1);
    match raw.next().as_deref() {
        Some("program") => return program::program(raw, &data_root()).await,
        Some("push") => return program::push(raw, &data_root()).await,
        _ => {}
    }
    let args = parse_args()?;
    let root = data_root();
    std::fs::create_dir_all(&args.out_dir).context("create --out dir")?;

    match args.command {
        Command::Report => report(&args, &root).await,
        Command::Replay => replay(&args, &root).await,
        Command::Record => record(&args, &root).await,
        Command::Anchor => anchor(&args).await,
        Command::VerifyCampaign => verify_campaign(&args, &root).await,
        Command::Cohort => cohort_campaign(&args, &root).await,
    }
}

/// Reconstruct each recipient's share from the event log and compare it against
/// Merkl's claim.
///
/// Merkl's numbers are evidence here, never input: the pipeline runs under
/// `ModeToken<Verify>`, which cannot unlock `Claimed::trust`.
async fn verify_campaign(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    use paralens_incentives::run::verify::{execute as run_verify, VerifyOptions};

    let campaign = args.campaign.clone().expect("checked in parse_args");
    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    let url = std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .context("ETH_RPC_URL is required for verify")?;
    let rpc = RpcClient::new(url, args.chain);

    // HyperSync for the range scan, RPC for point reads. `eth_getLogs` is
    // capped at a handful of blocks on public tiers, so without HyperSync a
    // campaign-width window simply cannot be scanned.
    let hypersync = HyperSyncProvider::from_env(ChainId::from_u64(args.chain), None)
        .context("HyperSync is required for verify — set ENVIO_API_TOKEN")?;
    let chain = HyperSyncReconstruction::new(hypersync, rpc, 1);

    eprintln!("[verify] reconstructing {campaign} (logs via HyperSync)");
    let started = std::time::Instant::now();
    let mut report = run_verify(
        &merkl,
        &chain,
        &VerifyOptions {
            campaign_id: campaign,
            top_recipients: args.top_recipients,
            samples: args.samples,
        },
    )
    .await
    .context("verify campaign")?;
    report.wall_seconds = Some(started.elapsed().as_secs());

    println!("Verification — {}", report.campaign_id);
    println!(
        "  window               {} → {}  (chain {})",
        report.window.start, report.window.end, report.chain_id
    );
    println!(
        "  accrual cutoff       {}  (merkl root {})",
        report.accrual_cutoff,
        report.merkl_root.chars().take(14).collect::<String>()
    );
    println!("  tolerance            {}", report.tolerance);
    println!();
    println!(
        "  {:<44}{:>12}{:>12}{:>12}  {:<22}{}",
        "recipient", "claimed", "derived", "divergence", "class", "anchor"
    );
    for row in &report.recipients {
        println!(
            "  {:<44}{:>12}{:>12}{:>12}  {:<22}{}",
            row.address,
            row.claimed_share,
            row.derived_share.as_deref().unwrap_or("—"),
            row.divergence
                .map_or_else(|| "—".to_string(), |value| format!("{value:+.6}")),
            format!("{:?}", row.class),
            if row.anchor_verified {
                format!("{} ok", row.anchor_checks)
            } else {
                "FAILED".to_string()
            }
        );
    }
    println!();
    if report.refusals.is_empty() {
        println!("  refusals             none");
    } else {
        for refusal in &report.refusals {
            println!("    - {}", refusal.display_line());
        }
    }
    println!(
        "  reconstructed        {} of {} claimed recipients",
        report.recipients_measured, report.recipients_claimed
    );
    println!(
        "  findings             {}  (unexplained divergences)",
        report.findings
    );
    println!("  output_hash          {}", report.output_hash);

    let path = args
        .out_dir
        .join(format!("verify-{}.json", report.run_id.replace(':', "_")));
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&report).context("serialize verify report")?,
    )
    .context("write verify artifact")?;
    eprintln!("[out] {}", path.display());

    // Persisted like a cohort run, so a reader can cite it instead of a log.
    // A run that established nothing is stored too: "nothing reconstructed"
    // is itself the answer, and the reader distinguishes it from agreement.
    let store = open_verify_store(root).await?;
    store
        .put_verify(&report)
        .await
        .map_err(|error| anyhow::anyhow!("persist verify run: {error}"))?;
    eprintln!("[verify] stored {}", report.run_id);

    // Zero findings means something only when something was checked. A run that
    // reconstructed nobody has established nothing, and must not exit cleanly
    // as though it had.
    anyhow::ensure!(
        report.established_anything(),
        "verified nothing: 0 of {} recipients were reconstructed — see the refusals above",
        report.recipients_claimed
    );
    Ok(())
}

/// Rebuild a holder's balance from the transfer log and check it against
/// independent on-chain reads — invariant I5.
///
/// This is the check that earns the right to call a reconstruction correct.
/// Equality is exact: for a fungible balance there is no source of legitimate
/// drift, so any difference is a missed log, a bad decode, or a gap.
async fn anchor(args: &Args) -> anyhow::Result<()> {
    use alloy_primitives::Address;
    use paralens_incentives::adapters::erc20::Erc20Reader;
    use paralens_incentives::positions::anchor::{verify, AnchorObservation};
    use paralens_incentives::positions::erc20::{changes_from_logs, fetch_transfer_logs};
    use paralens_incentives::positions::series::BalanceSeries;

    let url = std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .context("ETH_RPC_URL is required for anchor")?;
    let rpc = RpcClient::new(url, args.chain);

    let token: Address = args
        .token
        .as_deref()
        .expect("checked")
        .parse()
        .context("--token is not an address")?;
    let holder: Address = args
        .holder
        .as_deref()
        .expect("checked")
        .parse()
        .context("--holder is not an address")?;
    let from_block = args.from_block.expect("checked");
    let to_block = args.to_block.expect("checked");
    anyhow::ensure!(to_block > from_block, "--to must be greater than --from");

    let reader = Erc20Reader::new(rpc.clone(), token);

    eprintln!("[anchor] seeding at block {from_block}");
    let anchor_balance = reader
        .balance_of(holder, from_block)
        .await
        .context("seed balanceOf")?;

    eprintln!("[anchor] fetching transfer logs {from_block}..{to_block}");
    let logs = fetch_transfer_logs(&rpc, token, holder, from_block + 1, to_block)
        .await
        .context("fetch transfer logs")?;
    let changes = changes_from_logs(&logs, holder);
    eprintln!(
        "[anchor] {} logs, {} balance changes",
        logs.len(),
        changes.len()
    );

    let series = BalanceSeries::build(holder, token, from_block, anchor_balance, changes);

    // Sample across the range, skipping the seed block itself.
    let samples = args.samples.max(1);
    let span = to_block - from_block;
    let mut observations = Vec::new();
    for index in 1..=samples {
        let block = from_block + span * (index as u64) / (samples as u64);
        let observed = reader
            .balance_of(holder, block)
            .await
            .with_context(|| format!("balanceOf at {block}"))?;
        observations.push(AnchorObservation {
            block,
            balance: observed,
        });
    }

    let report = verify(&series, &observations);
    println!("I5 anchor — {token:#x} / {holder:#x}");
    println!("  seed block {from_block}  balance {anchor_balance}");
    for check in &report.checks {
        println!(
            "  block {:>10}  derived {:>34}  observed {:>34}  {}",
            check.block,
            check.derived,
            check.observed,
            if check.matches() { "MATCH" } else { "MISMATCH" }
        );
    }
    println!(
        "  verified: {}  ({} checks, {} mismatches)",
        report.verified(),
        report.checks.len(),
        report.mismatches().len()
    );

    if let Some(failure) = report.failure() {
        use paralens_incentives::positions::anchor::AnchorFailure;
        let explanation = match failure {
            AnchorFailure::Rebasing => {
                "balance grew with no transfers — this is a rebasing token, whose \
                 accrual emits no events and therefore cannot be reconstructed from logs"
            }
            AnchorFailure::IncompleteLog => {
                "reconstruction underflowed — the transfer log was incomplete"
            }
            AnchorFailure::Divergent => {
                "derived and observed disagree — a missed log, a bad decode, or a gap"
            }
        };
        println!("  failure: {failure:?} — {explanation}");
        anyhow::bail!("I5 failed: reconstruction does not reproduce on-chain state");
    }
    Ok(())
}

async fn report(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let campaign = args.campaign.clone().expect("checked in parse_args");
    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    eprintln!("[merkl] fetching campaign {campaign}");

    // Which protocol a campaign's positions live in decides which reader can
    // measure them, so the campaign is fetched before chain access is built.
    // The client archives every response by content id, so this is the same
    // snapshot the run below consumes — no extra fetch, no determinism risk.
    // Which venue a campaign's positions live in, and where to find its id.
    // Market campaigns name it in `params.market`; vault campaigns name no
    // market at all and the vault address is the opportunity's `identifier`.
    let (campaign_kind, venue_id, compute_chain) = match merkl.campaign_by_id(&campaign).await {
        Ok(snapshot) => {
            let value = snapshot.value;
            let rules = ScoringRules::parse(value.params.as_deref());
            let venue = match rules.market_id {
                Some(market) => Some(market),
                None => match merkl.opportunity(&value.opportunity_id).await {
                    Ok(opportunity) => Some(opportunity.value.identifier),
                    Err(error) => {
                        eprintln!("[merkl] could not read the opportunity's venue id: {error}");
                        None
                    }
                },
            };
            (value.kind.clone(), venue, Some(value.compute_chain_id))
        }
        Err(error) => {
            eprintln!("[merkl] could not pre-read campaign type: {error}");
            (String::new(), None, None)
        }
    };

    // The campaign states which chain it computes on, so that is the chain the
    // run uses. `--chain` stays available as an explicit assertion, and the two
    // disagreeing is a configuration error rather than something to read
    // through — a Base campaign against an Ethereum endpoint reads Ethereum
    // contracts for Base market ids (invariant I10).
    if let Some(chain) = compute_chain {
        if args.chain_was_given && chain != args.chain {
            anyhow::bail!(
                "campaign {campaign} computes on chain {chain} but --chain is {}. \
                 Drop --chain to use the campaign's own chain, or pass `--chain {chain}`.",
                args.chain
            );
        }
    }
    let run_chain = compute_chain.unwrap_or(args.chain);

    // A Uniswap campaign names its pool manager in `params`, and the
    // opportunity publishes a price for each currency. Both are needed to value
    // a two-sided position, and absent either it stays unmeasured.
    let (pool_manager, priced_tokens) = match merkl.campaign_by_id(&campaign).await {
        Ok(snapshot) => {
            let manager = snapshot
                .value
                .params
                .as_deref()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
                .and_then(|params| {
                    params
                        .get("poolManager")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|text| text.parse::<alloy_primitives::Address>().ok())
                });
            let tokens = merkl
                .opportunity(&snapshot.value.opportunity_id)
                .await
                .ok()
                .map(|opportunity| {
                    opportunity
                        .value
                        .tokens
                        .iter()
                        .filter_map(|token| {
                            Some(PricedToken {
                                address: token.address.parse().ok()?,
                                decimals: token.decimals,
                                price: token.price?,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (manager, tokens)
        }
        Err(_) => (None, Vec::new()),
    };

    // Chain access is optional: without an RPC the run still reports shares and
    // gross, and says plainly that leverage was not measured.
    // The endpoint is looked up from the campaign's chain rather than taken from
    // a single fixed variable, so running a Base campaign needs no environment
    // juggling and cannot silently inherit Ethereum's endpoint.
    let chain: Option<Box<dyn ChainAccess>> = match rpc_url_for_chain(run_chain) {
        Some(url) => {
            let rpc = RpcClient::new(url, run_chain);
            // A declared chain is not a measured one. Ask the node before
            // reading a single slot: `--chain 8453` against a mainnet URL
            // satisfies every check upstream while every read goes to Ethereum.
            rpc.verify_chain()
                .await
                .map_err(|error| anyhow::anyhow!("{error}. {}", configuration_hint(run_chain)))?;
            // Uniswap V4 is the one venue the generic selector cannot build:
            // valuing liquidity needs the pool manager and a price for each of
            // the pool's two currencies, both of which live in the campaign's
            // own params rather than in the selector's signature.
            let injected: Option<Box<dyn paralens_incentives::adapters::LeverageReader>> =
                if campaign_kind.eq_ignore_ascii_case("UNISWAP_V4") {
                    match (&pool_manager, priced_tokens.len()) {
                        (Some(manager), 2) => {
                            match UniswapV4Reader::for_chain(
                                rpc.clone(),
                                *manager,
                                priced_tokens.clone(),
                            ) {
                                Ok(reader) => Some(Box::new(reader) as Box<_>),
                                Err(error) => {
                                    eprintln!("[chain] no uniswap v4 reader: {error}");
                                    None
                                }
                            }
                        }
                        _ => {
                            eprintln!(
                                "[chain] uniswap v4 campaign is missing a pool manager or a \
                                 published price for both currencies — liquidity unmeasured"
                            );
                            None
                        }
                    }
                } else {
                    None
                };

            let reader = leverage_reader_with(
                &campaign_kind,
                venue_id.as_deref(),
                rpc.clone(),
                run_chain,
                injected,
            )
            .map_err(|error| anyhow::anyhow!("{error}"))?;
            match reader.as_ref() {
                Some(reader) => eprintln!(
                    "[chain] reading chain {} state ({} reader)",
                    run_chain,
                    reader.protocol()
                ),
                None => eprintln!(
                    "[chain] no leverage reader for campaign type `{campaign_kind}` — \
                     leverage will not be measured"
                ),
            }
            Some(Box::new(LiveChainAccess::new(rpc, None, 1, reader)))
        }
        None => {
            eprintln!(
                "[chain] no endpoint for chain {run_chain} — leverage will not be measured; {}",
                configuration_hint(run_chain)
            );
            None
        }
    };

    let options = DeriveOptions {
        campaign_id: campaign,
        top_recipients: args.top_recipients,
        samples: args.samples,
    };
    let report = execute(&merkl, chain.as_deref(), &options)
        .await
        .context("derive campaign")?;

    let store = open_store(root).await?;
    store
        .put_run(&report)
        .await
        .map_err(|error| anyhow::anyhow!("persist run: {error}"))?;

    let path = args
        .out_dir
        .join(format!("{}.json", report.run_id.replace(':', "_")));
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&report).context("serialize report")?,
    )
    .context("write report artifact")?;
    eprintln!("[out] {}", path.display());

    println!("{}", render(&report));
    Ok(())
}

async fn replay(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let run_id = args.run_id.clone().expect("checked in parse_args");
    let store = open_store(root).await?;
    let report = store
        .load_run(&run_id)
        .await
        .map_err(|error| anyhow::anyhow!("load run: {error}"))?
        .with_context(|| format!("run {run_id} not found"))?;

    let intact = report.verify_hash().context("verify output hash")?;
    println!("{}", render(&report));
    anyhow::ensure!(
        intact,
        "output hash mismatch: the stored artifact does not hash to {}",
        report.output_hash
    );
    eprintln!("[replay] output hash verified: {}", report.output_hash);
    Ok(())
}

/// Mint an offline fixture from live data, mirroring `paralens --dump-fixture`.
async fn record(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let campaign_id = args.campaign.clone().expect("checked in parse_args");
    let dir = args.fixture_dir.clone().expect("checked in parse_args");

    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    write_merkl_fixture(&merkl, &campaign_id, &dir).await?;
    eprintln!(
        "[record] add state.json by hand (frozen eth_call reads) and expected.json, \
         then review before committing — or record a cohort run with \
         `incentives cohort --campaign <id> --record <dir>`, which writes both"
    );
    Ok(())
}

/// Freeze a campaign's Merkl responses into `<dir>/merkl.json`, root included:
/// cohort and verify runs pin their windows to the root's accrual cutoff, so a
/// fixture without it cannot replay them.
async fn write_merkl_fixture(
    merkl: &HttpMerklClient,
    campaign_id: &str,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).context("create fixture dir")?;

    eprintln!("[record] fetching {campaign_id}");
    let campaign = merkl.campaign_by_id(campaign_id).await?.value;
    let opportunity = merkl.opportunity(&campaign.opportunity_id).await?.value;
    let siblings = merkl
        .campaigns_for_opportunity(&campaign.opportunity_id)
        .await?
        .value;
    let tvl = merkl.tvl_records(&campaign.opportunity_id).await?.value;
    let rewards = merkl
        .rewards(campaign.distribution_chain_id, &campaign.campaign_id)
        .await?
        .value;
    let root = merkl.live_root(campaign.distribution_chain_id).await?.value;

    // Re-serialize through `Value` so the fixture is the typed projection this
    // crate actually consumes, not whatever extra fields the API returned.
    let fixture = serde_json::json!({
        "root": {
            "root": root.root,
            "end_of_dispute_period": root.end_of_dispute_period,
        },
        "campaign": raw_campaign(campaign_id, &siblings)?,
        "opportunity": serde_json::to_value(RawOpportunity::from(&opportunity))?,
        "siblings": siblings
            .iter()
            .filter(|row| !row.campaign_id.eq_ignore_ascii_case(campaign_id))
            .map(RawCampaign::from)
            .collect::<Vec<_>>(),
        "tvl_records": tvl
            .iter()
            .map(|record| serde_json::json!({
                "timestamp": record.timestamp,
                "total": decimal_number(Some(record.total)),
                "avg": decimal_number(record.avg),
            }))
            .collect::<Vec<_>>(),
        "rewards": {
            "complete": rewards.complete,
            "rows": rewards.rows.iter().map(|row| serde_json::json!({
                "recipient": row.recipient,
                "amount": row.amount.to_string(),
                "claimed": row.claimed.to_string(),
                "pending": row.pending.to_string(),
                "reason": row.reason,
                "rewardTokenAddress": row.reward_token_address,
            })).collect::<Vec<_>>(),
        }
    });

    let path = dir.join("merkl.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&fixture)?).context("write merkl.json")?;
    eprintln!("[record] wrote {}", path.display());
    Ok(())
}

/// A pre-filled `expected.json` pinning what a recorded cohort run produced.
/// Every value comes from the run; `notes` is left for the reviewer, because a
/// fixture's reason for existing is not something a run can state.
fn expected_from_cohort(
    report: &paralens_incentives::run::cohort::CohortReport,
) -> serde_json::Value {
    let ratio = |value: &Option<String>| value.clone().unwrap_or_else(|| "none".into());
    let mut refusal_reasons: Vec<String> = report
        .refusals
        .iter()
        .map(|refusal| format!("{:?}", refusal.reason))
        .collect();
    refusal_reasons.sort();
    refusal_reasons.dedup();
    serde_json::json!({
        "campaign_id": report.campaign_id,
        "category": "cohort",
        "notes": "TODO: why this fixture exists and what it pins — write before committing.",
        "cohort_run": {
            "method": report.method,
            "samples_per_window": report.samples_per_window,
            "recipients_measured": report.recipients_measured,
            "absent_in_baseline": report.absent_in_baseline,
            "retention_is_final": report.retention_is_final,
            "weighted_retention": ratio(&report.weighted_retention),
            "weighted_retention_bound": format!("{:?}", report.weighted_retention_bound),
            "reward_share_measured": ratio(&report.reward_share_measured),
            "during_vs_baseline": report.recipients.iter()
                .map(|row| (row.address.clone(), ratio(&row.balance.during_vs_baseline)))
                .collect::<std::collections::BTreeMap<_, _>>(),
            "retained_vs_during": report.recipients.iter()
                .map(|row| (row.address.clone(), ratio(&row.balance.retained_vs_during)))
                .collect::<std::collections::BTreeMap<_, _>>(),
            "all_anchors_verified": report.recipients.iter().all(|row| row.anchor_verified),
            "post_window_incentivized": report.post_window_incentivized(),
            "baseline_window_incentivized": report.concurrent_incentives.iter().any(|entry| {
                entry.window == paralens_incentives::run::cohort::IncentivizedWindow::Baseline
            }),
            "refusal_reasons": refusal_reasons,
        }
    })
}

// --- fixture serialization helpers -----------------------------------------

/// Emit a decimal as a raw JSON *number* token, preserving every digit.
///
/// Going via `f64` here would spend the precision the model works to keep:
/// fixtures are parsed back through `RawValue`, so writing the exact text is
/// what makes a recorded fixture round-trip bit-for-bit.
fn decimal_number(
    value: Option<rust_decimal::Decimal>,
) -> Option<Box<serde_json::value::RawValue>> {
    let value = value?;
    serde_json::value::RawValue::from_string(value.normalize().to_string()).ok()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RawCampaign {
    campaign_id: String,
    compute_chain_id: u64,
    distribution_chain_id: u64,
    #[serde(rename = "type")]
    kind: String,
    opportunity_id: String,
    amount: String,
    start_timestamp: i64,
    end_timestamp: i64,
    daily_rewards: Option<Box<serde_json::value::RawValue>>,
    creator_address: Option<String>,
    reward_token: Option<serde_json::Value>,
    params: Option<serde_json::Value>,
}

impl From<&paralens_incentives::merkl::model::CampaignRow> for RawCampaign {
    fn from(row: &paralens_incentives::merkl::model::CampaignRow) -> Self {
        Self {
            campaign_id: row.campaign_id.clone(),
            compute_chain_id: row.compute_chain_id,
            distribution_chain_id: row.distribution_chain_id,
            kind: row.kind.clone(),
            opportunity_id: row.opportunity_id.clone(),
            amount: row.amount.to_string(),
            start_timestamp: row.start_timestamp,
            end_timestamp: row.end_timestamp,
            daily_rewards: decimal_number(row.daily_rewards),
            creator_address: row.creator_address.clone(),
            reward_token: row.reward_token.as_ref().map(|token| {
                serde_json::json!({
                    "address": token.address,
                    "symbol": token.symbol,
                    "decimals": token.decimals,
                    "price": decimal_number(token.price),
                })
            }),
            params: row
                .params
                .as_ref()
                .and_then(|raw| serde_json::from_str(raw.get()).ok()),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RawOpportunity {
    id: String,
    chain_id: u64,
    #[serde(rename = "type")]
    kind: String,
    identifier: String,
    name: String,
    status: String,
    tvl: Option<Box<serde_json::value::RawValue>>,
    apr: Option<Box<serde_json::value::RawValue>>,
    native_apr: Option<Box<serde_json::value::RawValue>>,
    daily_rewards: Option<Box<serde_json::value::RawValue>>,
}

impl From<&paralens_incentives::merkl::model::OpportunityRow> for RawOpportunity {
    fn from(row: &paralens_incentives::merkl::model::OpportunityRow) -> Self {
        Self {
            id: row.id.clone(),
            chain_id: row.chain_id,
            kind: row.kind.clone(),
            identifier: row.identifier.clone(),
            name: row.name.clone(),
            status: row.status.clone(),
            tvl: decimal_number(row.tvl),
            apr: decimal_number(row.apr),
            native_apr: decimal_number(row.native_apr),
            daily_rewards: decimal_number(row.daily_rewards),
        }
    }
}

fn raw_campaign(
    campaign_id: &str,
    all: &[paralens_incentives::merkl::model::CampaignRow],
) -> anyhow::Result<serde_json::Value> {
    let row = all
        .iter()
        .find(|row| row.campaign_id.eq_ignore_ascii_case(campaign_id))
        .with_context(|| format!("campaign {campaign_id} absent from opportunity listing"))?;
    Ok(serde_json::to_value(RawCampaign::from(row))?)
}

/// Cohort mode: what the rewarded addresses did before, during and after.
async fn cohort_campaign(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    use paralens_incentives::run::cohort::{execute as run_cohort, CohortOptions};

    let campaign = args.campaign.clone().expect("checked in parse_args");
    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    // The campaign's own chain picks the endpoint, exactly as derive mode does
    // (invariant I10). Reading a cohort's balances from the wrong chain would
    // reconstruct unrelated transfers.
    let compute_chain = match merkl.campaign_by_id(&campaign).await {
        Ok(snapshot) => snapshot.value.compute_chain_id,
        Err(_) => args.chain,
    };
    if args.chain_was_given && compute_chain != args.chain {
        anyhow::bail!(
            "campaign {campaign} computes on chain {compute_chain} but --chain is {}. \
             Drop --chain to use the campaign's own chain.",
            args.chain
        );
    }
    let url = rpc_url_for_chain(compute_chain).with_context(|| {
        format!(
            "no endpoint for chain {compute_chain}; {}",
            configuration_hint(compute_chain)
        )
    })?;
    let rpc = RpcClient::new(url, compute_chain);
    rpc.verify_chain()
        .await
        .map_err(|error| anyhow::anyhow!("{error}. {}", configuration_hint(compute_chain)))?;

    // Transfer reconstruction needs HyperSync for the range scan; sampled
    // lending positions need only the RPC's point reads. Without HyperSync the
    // run still measures lending campaigns and refuses token reconstruction
    // with a state-read refusal rather than failing to start.
    let hypersync_chain;
    let rpc_chain;
    let live: &dyn paralens_incentives::run::verify::ReconstructionAccess =
        match HyperSyncProvider::from_env(ChainId::from_u64(compute_chain), None) {
            Ok(hypersync) => {
                hypersync_chain = HyperSyncReconstruction::new(hypersync, rpc, 1);
                &hypersync_chain
            }
            Err(error) => {
                eprintln!(
                    "[cohort] HyperSync unavailable ({error}); point reads only — \
                     lending campaigns are measured, token reconstruction is not"
                );
                rpc_chain = LiveChainAccess::new(rpc, None, 1, None);
                &rpc_chain
            }
        };
    let recorder = args
        .record_dir
        .as_ref()
        .map(|_| paralens_incentives::fixture::RecordingAccess::new(live));
    let chain: &dyn paralens_incentives::run::verify::ReconstructionAccess = match &recorder {
        Some(recorder) => recorder,
        None => live,
    };

    eprintln!("[cohort] measuring {campaign} across baseline/campaign/post");
    let report = run_cohort(
        &merkl,
        chain,
        &CohortOptions {
            campaign_id: campaign.clone(),
            top_recipients: args.top_recipients,
            samples: args.samples,
            window_samples: args.window_samples,
        },
    )
    .await
    .context("cohort campaign")?;

    if let (Some(recorder), Some(dir)) = (&recorder, &args.record_dir) {
        write_merkl_fixture(&merkl, &campaign, dir).await?;
        std::fs::write(
            dir.join("state.json"),
            serde_json::to_vec_pretty(&recorder.state_json())?,
        )
        .context("write state.json")?;
        std::fs::write(
            dir.join("expected.json"),
            serde_json::to_vec_pretty(&expected_from_cohort(&report))?,
        )
        .context("write expected.json")?;
        eprintln!(
            "[cohort] recorded fixture in {} — review expected.json and write its notes before committing",
            dir.display()
        );
    }

    println!("Cohort behavior — {}", report.campaign_id);
    match (&report.method, &report.position) {
        (paralens_incentives::run::cohort::CohortMethod::SampledState, Some(position)) => println!(
            "  method               sampled state — {} read at {} points per window",
            position.describe(),
            report.samples_per_window.unwrap_or_default()
        ),
        _ => println!("  method               transfer reconstruction (anchored)"),
    }
    println!(
        "  baseline             {} → {}",
        report.windows.baseline.start, report.windows.baseline.end
    );
    println!(
        "  campaign             {} → {}",
        report.windows.campaign.start, report.windows.campaign.end
    );
    println!(
        "  post ({}h)           {} → {}",
        report.retention_horizon_seconds / 3600,
        report.windows.post.start,
        report.windows.post.end
    );
    println!();
    if !report.established_anything() {
        println!("  nothing reconstructed — this run establishes no behavior at all");
    } else {
        println!(
            "  recipients           {} measured, {} held nothing in the baseline",
            report.recipients_measured, report.absent_in_baseline
        );
        if let Some(share) = &report.reward_share_measured {
            println!("  coverage             measured recipients hold {share} of all rewards");
        }
        for entry in &report.concurrent_incentives {
            let window = match entry.window {
                paralens_incentives::run::cohort::IncentivizedWindow::Baseline => "baseline",
                paralens_incentives::run::cohort::IncentivizedWindow::Post => "post",
            };
            println!(
                "  incentives continued campaign {} paid during the {window} window ({} → {})",
                entry.campaign_id, entry.start, entry.end
            );
        }
        if report.post_window_incentivized() {
            println!(
                "  note                 the post window was itself incentivized: retention here is \
                 capital that stayed WHILE incentives continued, not after they stopped"
            );
        }
        let bound = match report.weighted_retention_bound {
            paralens_incentives::trust::Bound::Unknown => "~",
            paralens_incentives::trust::Bound::Lower => ">=",
            paralens_incentives::trust::Bound::Upper => "<=",
            paralens_incentives::trust::Bound::Exact => "",
        };
        match &report.weighted_retention {
            Some(value) => println!(
                "  weighted retention   {bound}{value} of campaign-period exposure still held at \
                 the horizon (reward-weighted)"
            ),
            None => println!(
                "  weighted retention   withheld — retention is not final, so the figure \
                 would move"
            ),
        }
        println!();
        for row in &report.recipients {
            let during = row
                .balance
                .during_vs_baseline
                .as_deref()
                .unwrap_or("n/a (absent before)");
            let retained = row.balance.retained_vs_during.as_deref().unwrap_or("n/a");
            println!(
                "    {}  reward {}  during/baseline {}  retained {}{}",
                row.address,
                row.reward_share,
                during,
                retained,
                if row.anchor_verified {
                    ""
                } else {
                    "  [UNANCHORED — not evidence]"
                }
            );
        }
    }
    println!();
    println!(
        "  note                 these are measurements against a baseline, not claims \
         about cause"
    );
    if report.refusals.is_empty() {
        println!("  refusals             none");
    } else {
        println!("  refusals             {}", report.refusals.len());
        for refusal in &report.refusals {
            println!("    - {}", refusal.display_line());
        }
    }
    println!("  output hash          {}", report.output_hash);

    // A cohort run used to be computed, printed and discarded — so the reader
    // had nothing to show and every retention question stayed unanswerable even
    // once a campaign had ended. Persisting it is what closes the cycle.
    let store = open_cohort_store(root).await?;
    store
        .put_cohort(&report)
        .await
        .map_err(|error| anyhow::anyhow!("persist cohort run: {error}"))?;
    eprintln!("[cohort] stored {}", report.run_id);
    Ok(())
}
