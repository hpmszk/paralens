//! `incentives program …` and `incentives push` — operator commands for the
//! programs a sponsor's link reads, and for moving a local store to Postgres.
//!
//! A program is configuration beside the runs (see `paralens_incentives::program`),
//! so these commands write the same backend `report` does: Postgres when
//! `DATABASE_URL` is set, files under `PARALENS_DATA_DIR` otherwise.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use paralens_incentives::campaign::window::Finality;
use paralens_incentives::program::{Audience, Program};
use paralens_incentives::report::artifact::RunSummary;
use paralens_incentives::store::file::FileRunStore;
use paralens_incentives::store::pg::PgRunStore;
use paralens_incentives::store::{CohortStore, ProgramStore, RunStore, VerifyStore};

pub const USAGE: &str = "usage:\n  \
    incentives program opportunities\n  \
    incentives program add <slug> --name <name> --opportunity <id> [--opportunity <id> ...] [--audience sponsor|platform]\n  \
    incentives program set <slug> [--name <name>] [--opportunity <id> ...] [--audience sponsor|platform]\n  \
    incentives program rotate-key <slug>\n  \
    incentives program list\n  \
    incentives program remove <slug>\n  \
    incentives push --to pg\n\n\
    A program is served at https://<slug>.$PARALENS_PUBLIC_DOMAIN (default paralens.ai)\n\
    and opened with the share key printed by `add` and `rotate-key`. The key is\n\
    shown once; only its hash is stored.\n\n\
    --audience platform writes the link for the distributor the campaigns run on\n\
    (Merkl): a view across the opportunities that never names a sponsor.";

trait Store: RunStore + CohortStore + ProgramStore {}
impl<T: RunStore + CohortStore + ProgramStore> Store for T {}

async fn open(root: &Path) -> anyhow::Result<Box<dyn Store>> {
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

fn share_url(slug: &str, key: &str) -> String {
    let domain = std::env::var("PARALENS_PUBLIC_DOMAIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "paralens.ai".to_string());
    format!("https://{slug}.{domain}/?k={key}")
}

struct Flags {
    positional: Vec<String>,
    name: Option<String>,
    opportunities: Vec<String>,
    to: Option<String>,
    audience: Option<Audience>,
}

fn flags(args: impl Iterator<Item = String>) -> anyhow::Result<Flags> {
    let mut parsed = Flags {
        positional: Vec::new(),
        name: None,
        opportunities: Vec::new(),
        to: None,
        audience: None,
    };
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--name" => parsed.name = Some(args.next().context("--name needs a value")?),
            "--opportunity" => parsed
                .opportunities
                .push(args.next().context("--opportunity needs a value")?),
            "--to" => parsed.to = Some(args.next().context("--to needs a value")?),
            "--audience" => {
                parsed.audience = Some(match args.next().as_deref() {
                    Some("sponsor") => Audience::Sponsor,
                    Some("platform") => Audience::Platform,
                    _ => anyhow::bail!("--audience is sponsor or platform"),
                });
            }
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                std::process::exit(0);
            }
            flag if flag.starts_with("--") => anyhow::bail!("unknown argument: {flag}\n\n{USAGE}"),
            _ => parsed.positional.push(arg),
        }
    }
    Ok(parsed)
}

/// Entry point for `incentives program <action> …`.
pub async fn program(mut args: impl Iterator<Item = String>, root: &Path) -> anyhow::Result<()> {
    let action = args.next().unwrap_or_default();
    let flags = flags(args)?;
    let slug = || {
        flags
            .positional
            .first()
            .cloned()
            .with_context(|| format!("a program slug is required\n\n{USAGE}"))
    };
    let store = open(root).await?;

    match action.as_str() {
        "opportunities" => {
            let runs = store.list_runs().await?;
            print_opportunities(&runs);
        }
        "list" => {
            for program in store.list_programs().await? {
                println!(
                    "{:<16} {:<24} {:<9} {}",
                    program.slug,
                    program.name,
                    format!("{:?}", program.audience).to_lowercase(),
                    program.opportunity_ids.join(", ")
                );
            }
        }
        "add" => {
            let slug = slug()?;
            anyhow::ensure!(
                store.load_program(&slug).await?.is_none(),
                "program {slug} exists; use `program set` or `program rotate-key`"
            );
            let name = flags.name.clone().context("--name is required")?;
            let (mut program, key) = Program::create(&slug, &name, flags.opportunities.clone())?;
            program.audience = flags.audience.unwrap_or_default();
            store.put_program(&program).await?;
            report_membership(&program, &store.list_runs().await?);
            println!("\n{}", share_url(&program.slug, &key));
            eprintln!("(the key is shown once; `program rotate-key {slug}` issues a new one)");
        }
        "set" => {
            let slug = slug()?;
            let mut program = store
                .load_program(&slug)
                .await?
                .with_context(|| format!("no program {slug}"))?;
            if let Some(name) = &flags.name {
                anyhow::ensure!(!name.trim().is_empty(), "--name cannot be empty");
                program.name = name.trim().to_string();
            }
            if !flags.opportunities.is_empty() {
                program.set_opportunities(flags.opportunities.clone())?;
            }
            if let Some(audience) = flags.audience {
                program.audience = audience;
            }
            store.put_program(&program).await?;
            report_membership(&program, &store.list_runs().await?);
        }
        "rotate-key" => {
            let slug = slug()?;
            let mut program = store
                .load_program(&slug)
                .await?
                .with_context(|| format!("no program {slug}"))?;
            let key = program.rotate_key()?;
            store.put_program(&program).await?;
            println!("{}", share_url(&program.slug, &key));
            eprintln!("(the previous link no longer opens)");
        }
        "remove" => {
            let slug = slug()?;
            store.delete_program(&slug).await?;
            eprintln!("removed {slug}; its runs are untouched");
        }
        _ => anyhow::bail!("{USAGE}"),
    }
    Ok(())
}

/// Every opportunity in the store, to choose a program's members from.
fn print_opportunities(runs: &[RunSummary]) {
    let mut by_opportunity: BTreeMap<&str, Vec<&RunSummary>> = BTreeMap::new();
    for run in runs {
        by_opportunity
            .entry(run.campaign.opportunity_id.as_str())
            .or_default()
            .push(run);
    }
    println!(
        "{:<22} {:<6} {:<5} {:<24} name",
        "opportunity", "runs", "final", "kind"
    );
    for (opportunity, runs) in by_opportunity {
        let finals = runs
            .iter()
            .filter(|run| run.window.finality == Finality::Final)
            .count();
        println!(
            "{:<22} {:<6} {:<5} {:<24} {}",
            opportunity,
            runs.len(),
            finals,
            runs[0].campaign.kind,
            runs[0].campaign.name
        );
    }
}

/// Say which of a program's opportunities the store can already read, so a
/// typo in an id shows up now rather than as an empty page.
fn report_membership(program: &Program, runs: &[RunSummary]) {
    eprintln!("program {} ({}):", program.slug, program.name);
    for opportunity in &program.opportunity_ids {
        let matching: Vec<&RunSummary> = runs
            .iter()
            .filter(|run| &run.campaign.opportunity_id == opportunity)
            .collect();
        match matching.first() {
            None => eprintln!("  {opportunity}: no runs in the store yet"),
            Some(run) => {
                let finals = matching
                    .iter()
                    .filter(|run| run.window.finality == Finality::Final)
                    .count();
                eprintln!(
                    "  {opportunity}: {} — {} run(s), {finals} final",
                    run.campaign.name,
                    matching.len()
                );
            }
        }
    }
}

/// `incentives push --to pg`: copy every run, cohort run, verify run and program from the
/// file store under `PARALENS_DATA_DIR` into `DATABASE_URL`. Idempotent, since
/// every store write replaces by id, and each run keeps the write time the file
/// store recorded — the only chronology runs have.
pub async fn push(args: impl Iterator<Item = String>, root: &Path) -> anyhow::Result<()> {
    let flags = flags(args)?;
    anyhow::ensure!(
        flags.to.as_deref() == Some("pg"),
        "only `--to pg` is supported\n\n{USAGE}"
    );
    let target = PgRunStore::from_env()
        .await?
        .context("DATABASE_URL must be set to push to Postgres")?;
    let source = FileRunStore::open(root).context("open file store")?;
    eprintln!("[push] {} -> postgres", root.display());

    let summaries = source.list_runs().await?;
    for summary in &summaries {
        let report = source
            .load_run(&summary.run_id)
            .await?
            .with_context(|| format!("run {} vanished while pushing", summary.run_id))?;
        target.import_run(&report, summary.stored_at).await?;
    }
    let cohorts = source.list_cohorts().await?;
    for cohort in &cohorts {
        target
            .import_cohort(&cohort.report, cohort.stored_at)
            .await?;
    }
    // A verify run's identity is its content id, so a rerun against the same
    // root is the same row; write time orders nothing a reader relies on.
    let verifies = source.list_verifies().await?;
    for verify in &verifies {
        target.put_verify(&verify.report).await?;
    }
    let programs = source.list_programs().await?;
    for program in &programs {
        target.put_program(program).await?;
    }
    eprintln!(
        "[push] {} runs, {} cohort runs, {} verify runs, {} programs",
        summaries.len(),
        cohorts.len(),
        verifies.len(),
        programs.len()
    );
    Ok(())
}
