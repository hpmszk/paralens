//! Headless incremental wallet transaction classification, with resume.
//!
//! Progress goes to stderr via the `progress*` helpers; there is no terminal UI.
//! Checkpointing is preserved so a long run can be interrupted and resumed
//! (`--resume-classify`) — that used to live only on the TUI path.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alloy_primitives::B256;
use anyhow::Context;
use paralens::reconstruction::ingestion::ChainId;
use paralens::registry::RegistryResolverImpl;
use paralens_wallet::presentation::intel_row::{WalletClassifyRowV4, WalletRowContext};
use serde::{Deserialize, Serialize};

use crate::{classify_transaction, progress, progress_phase, progress_step, verbose_stage};
use paralens::reconstruction::ingestion::ChainProvider;
use paralens::wallet_query::WalletTxRef;

const CACHE_DIR: &str = ".cache";
/// Save a checkpoint every N classified transactions.
const CHECKPOINT_INTERVAL: usize = 25;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyRow {
    #[serde(default)]
    pub schema_version: u32,
    pub hash: String,
    pub intent: String,
    #[serde(default)]
    pub intent_status: String,
    #[serde(default)]
    pub intent_confidence: String,
    #[serde(default)]
    pub signer: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub block_number: u64,
    #[serde(default)]
    pub reverted: bool,
    #[serde(default, alias = "gas_usd")]
    pub fee_usd: String,
    #[serde(default)]
    pub received_usd: String,
    #[serde(default, alias = "pnl_usd")]
    pub net_tx_usd: String,
    #[serde(default)]
    pub priced: String,
    #[serde(default)]
    pub flags: String,
    pub motifs: String,
    #[serde(default)]
    pub fragments: String,
    #[serde(default)]
    pub gas_native: String,
    #[serde(default)]
    pub unpriced_assets: String,
    #[serde(default)]
    pub warnings: String,
    #[serde(default)]
    pub refusals: String,
    #[serde(default)]
    pub legacy_pnl_usd: String,
}

/// Migrate checkpoint rows from the old `gas` / `partial $pnl` display format.
fn sanitize_classify_row(row: &mut ClassifyRow) {
    if row.schema_version == 0 {
        row.schema_version = 1;
    }
    if row.net_tx_usd.is_empty() {
        row.net_tx_usd = "—".into();
    }
    if row.intent_status.is_empty() {
        row.intent_status = "Unknown".into();
    }
    if row.intent_confidence.is_empty() {
        row.intent_confidence = "Low".into();
    }
    if row.signer.is_empty() {
        row.signer = "—".into();
    }
    if row.actor.is_empty() {
        row.actor = "—".into();
    }
    if row.priced.is_empty() {
        row.priced = "0/0".into();
    }
    if row.flags.is_empty() {
        row.flags = if row.intent.starts_with("error:") {
            "err".into()
        } else {
            "legacy".into()
        };
    }
    if let Some(rest) = row.net_tx_usd.strip_prefix("partial ") {
        let value = rest.trim();
        if row.received_usd.is_empty() || row.received_usd == "—" {
            row.received_usd = if value.starts_with('$') {
                value.to_string()
            } else {
                format!("${value}")
            };
        }
        row.net_tx_usd = "—".into();
    }
}

impl From<WalletClassifyRowV4> for ClassifyRow {
    fn from(row: WalletClassifyRowV4) -> Self {
        Self {
            schema_version: row.schema_version,
            hash: row.hash,
            intent: row.intent,
            intent_status: row.intent_status,
            intent_confidence: row.intent_confidence,
            signer: row.signer,
            actor: row.actor,
            block_number: row.block_number,
            reverted: row.reverted,
            fee_usd: row.fee_usd.text,
            received_usd: row.received_usd.text,
            net_tx_usd: row.net_tx_usd.text,
            priced: row.priced,
            flags: row.flags.join(","),
            motifs: row.motifs,
            fragments: row.fragments,
            gas_native: row.gas_native,
            unpriced_assets: row
                .unpriced_assets
                .into_iter()
                .map(|asset| asset.label)
                .collect::<Vec<_>>()
                .join(", "),
            warnings: row.warnings.join(", "),
            refusals: row.refusals.join("; "),
            legacy_pnl_usd: row.legacy_pnl_usd.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyCheckpoint {
    pub address: String,
    pub total: usize,
    pub next_index: usize,
    pub rows: Vec<ClassifyRow>,
    pub summary: BTreeMap<String, usize>,
    pub unclassified_count: usize,
}

pub struct ClassifyRunResult {
    pub rows: Vec<ClassifyRow>,
    pub summary: BTreeMap<String, usize>,
    pub unclassified_count: usize,
    pub elapsed_ms: u128,
    pub stopped_early: bool,
}

pub fn classify_checkpoint_path(address: &str) -> PathBuf {
    Path::new(CACHE_DIR)
        .join("wallets")
        .join(format!("{address}.classify_checkpoint.json"))
}

pub fn load_classify_checkpoint(path: &Path) -> anyhow::Result<Option<ClassifyCheckpoint>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let mut checkpoint: ClassifyCheckpoint = serde_json::from_slice(&bytes)?;
    for row in &mut checkpoint.rows {
        sanitize_classify_row(row);
    }
    Ok(Some(checkpoint))
}

pub fn save_classify_checkpoint(
    path: &Path,
    checkpoint: &ClassifyCheckpoint,
) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(checkpoint)?)?;
    Ok(())
}

pub fn delete_classify_checkpoint(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn short_hash(hash: &str) -> String {
    if hash.len() <= 14 {
        return hash.to_string();
    }
    format!("{}…{}", &hash[..8], &hash[hash.len() - 4..])
}

/// Classify `to_classify` headlessly, resuming from a checkpoint when asked and
/// saving one every [`CHECKPOINT_INTERVAL`] transactions.
#[allow(clippy::too_many_arguments)]
pub async fn run_classification(
    wallet: &str,
    to_classify: &[WalletTxRef],
    provider: &impl ChainProvider,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    resume_classify: bool,
    verbose: bool,
) -> anyhow::Result<ClassifyRunResult> {
    let checkpoint_path = classify_checkpoint_path(wallet);
    let total = to_classify.len();

    // Resume state, when a valid checkpoint exists for this exact work list.
    let mut start_index = 0usize;
    let mut rows: Vec<ClassifyRow> = Vec::with_capacity(total);
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut unclassified_count = 0usize;

    if resume_classify {
        if let Some(cp) = load_classify_checkpoint(&checkpoint_path)? {
            if cp.address != wallet {
                anyhow::bail!("checkpoint address mismatch");
            }
            if cp.total != total {
                anyhow::bail!(
                    "checkpoint was for {} txs but current list has {total} — re-run without --resume-classify or refresh with the same limit",
                    cp.total,
                );
            }
            start_index = cp.next_index;
            rows = cp.rows;
            summary = cp.summary;
            unclassified_count = cp.unclassified_count;
            progress_phase(format!("resuming from checkpoint at {start_index}/{total}"));
        }
    }

    let started = Instant::now();
    progress_phase(format!("classify transactions ({start_index}/{total})"));

    for (index, tx) in to_classify.iter().enumerate().skip(start_index) {
        let tx_hash: B256 = tx
            .hash
            .parse()
            .with_context(|| format!("invalid tx hash {}", tx.hash))?;
        let n = index + 1;
        let on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)> =
            if verbose { Some(&verbose_stage) } else { None };
        if verbose {
            progress_step(format!(
                "[{n}/{total}] {} block={}",
                short_hash(&tx.hash),
                tx.block_number
            ));
        }
        let tx_started = Instant::now();
        let ctx = WalletRowContext {
            wallet_address: wallet.to_string(),
            tx_index: index as u32,
        };
        let outcome =
            classify_transaction(provider, registry, rpc_url, tx_hash, chain_id, ctx, on_stage)
                .await;
        if outcome.unclassified {
            unclassified_count += 1;
        }
        *summary.entry(outcome.row.intent.clone()).or_default() += 1;
        let status = if outcome.unclassified {
            "unclassified"
        } else {
            "ok"
        };
        progress(format!(
            "[{n}/{total}] {} block={} intent={} status={status} {}ms",
            short_hash(&tx.hash),
            tx.block_number,
            outcome.row.intent_label,
            tx_started.elapsed().as_millis()
        ));
        rows.push(ClassifyRow::from(outcome.row));

        if n % CHECKPOINT_INTERVAL == 0 && n < total {
            save_classify_checkpoint(
                &checkpoint_path,
                &ClassifyCheckpoint {
                    address: wallet.to_string(),
                    total,
                    next_index: n,
                    rows: rows.clone(),
                    summary: summary.clone(),
                    unclassified_count,
                },
            )?;
        }
    }

    // Completed the full list — the checkpoint is no longer meaningful.
    delete_classify_checkpoint(&checkpoint_path).ok();

    Ok(ClassifyRunResult {
        rows,
        summary,
        unclassified_count,
        elapsed_ms: started.elapsed().as_millis(),
        stopped_early: false,
    })
}
