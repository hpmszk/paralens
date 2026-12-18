//! The `TxFactSink` seam — where classified transactions land in the warehouse.
//!
//! [`TxFact`] is the hot, projected subset of [`WalletClassifyRowV4`] that powers
//! discovery, search, and the smart-money leaderboard (the full analysis blob
//! stays in `tx_outcomes`). Writing goes through the [`TxFactSink`] trait so the
//! storage target is swappable:
//!
//! * [`PostgresFactSink`] — the Milestone 1 warehouse (`tx_facts` table);
//! * [`LocalFactSink`] — a newline-delimited-JSON file for offline runs, the
//!   corpus, and `DATABASE_URL`-less local dev;
//! * a ClickHouse sink is a later drop-in against this same trait — no schema or
//!   call-site change here.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::classify::CLASSIFIER_VERSION;
use crate::presentation::intel_row::WalletClassifyRowV4;

/// The projected hot columns of a classified transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxFact {
    pub chain_id: u64,
    pub tx_hash: String,
    pub block_number: u64,
    pub block_timestamp: u64,
    pub signer: String,
    pub actor: String,
    pub tx_to: String,
    pub intent: String,
    pub intent_status: String,
    pub primary_motifs: Vec<String>,
    pub behavioral_tags: Vec<String>,
    pub protocols: Vec<String>,
    pub net_usd: Option<f64>,
    pub realized_pnl_usd: Option<f64>,
    pub structural_profit_usd: Option<f64>,
    pub fee_usd: f64,
    pub actor_ne_signer: bool,
    pub has_flash_loan: bool,
    pub has_cyclic_arbitrage: bool,
    pub classifier_version: u32,
}

impl TxFact {
    /// Project a classified row into its warehouse fact. Pure and total — every
    /// row yields a fact (unclassified rows carry their error intent).
    #[must_use]
    pub fn from_row(chain_id: u64, row: &WalletClassifyRowV4) -> Self {
        TxFact {
            chain_id,
            tx_hash: row.hash.clone(),
            block_number: row.block_number,
            block_timestamp: row.block_timestamp,
            signer: row.signer.clone(),
            actor: row.actor.clone(),
            tx_to: row.tx_to.clone(),
            intent: row.intent.clone(),
            intent_status: row.intent_status.clone(),
            // `motifs` is the human-readable, comma-separated motif summary (e.g.
            // "LinearTransfer, StructuralExchange×4"); `primary_motif_ids` are
            // numeric indices, useless for search. Store the names.
            primary_motifs: split_commas(&row.motifs),
            behavioral_tags: split_pipe(&row.behavioral_tags),
            protocols: split_pipe(&row.protocols),
            net_usd: money_to_f64(&row.net_tx_usd),
            realized_pnl_usd: money_to_f64(&row.realized_pnl_usd),
            structural_profit_usd: money_to_f64(&row.structural_profit_usd),
            fee_usd: money_to_f64(&row.fee_usd).unwrap_or(0.0),
            actor_ne_signer: !row.intent_actor_matches_signer,
            has_flash_loan: row.has_flash_loan_motif == "true",
            has_cyclic_arbitrage: row.has_cyclic_arbitrage == "true",
            classifier_version: CLASSIFIER_VERSION,
        }
    }
}

/// Batch-write classified facts to a warehouse. Implementations must be
/// idempotent per `(chain_id, tx_hash)` so a re-run of the same slice converges.
#[async_trait]
pub trait TxFactSink: Send + Sync {
    /// Write a batch; returns the number of rows written. An empty batch is a
    /// no-op returning `Ok(0)`.
    async fn write_batch(&self, facts: &[TxFact]) -> anyhow::Result<u64>;
}

/// Postgres `tx_facts` sink — the Milestone 1 warehouse target.
#[derive(Clone)]
pub struct PostgresFactSink {
    pool: PgPool,
}

impl PostgresFactSink {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl TxFactSink for PostgresFactSink {
    async fn write_batch(&self, facts: &[TxFact]) -> anyhow::Result<u64> {
        if facts.is_empty() {
            return Ok(0);
        }
        let mut written = 0u64;
        let mut tx = self.pool.begin().await?;
        for f in facts {
            sqlx::query(
                r#"
                INSERT INTO tx_facts (
                    chain_id, tx_hash, block_number, block_timestamp, signer, actor, tx_to,
                    intent, intent_status, primary_motifs, behavioral_tags, protocols,
                    net_usd, realized_pnl_usd, structural_profit_usd, fee_usd,
                    actor_ne_signer, has_flash_loan, has_cyclic_arbitrage, classifier_version
                )
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
                ON CONFLICT (chain_id, tx_hash) DO UPDATE SET
                    block_number = EXCLUDED.block_number,
                    block_timestamp = EXCLUDED.block_timestamp,
                    signer = EXCLUDED.signer,
                    actor = EXCLUDED.actor,
                    tx_to = EXCLUDED.tx_to,
                    intent = EXCLUDED.intent,
                    intent_status = EXCLUDED.intent_status,
                    primary_motifs = EXCLUDED.primary_motifs,
                    behavioral_tags = EXCLUDED.behavioral_tags,
                    protocols = EXCLUDED.protocols,
                    net_usd = EXCLUDED.net_usd,
                    realized_pnl_usd = EXCLUDED.realized_pnl_usd,
                    structural_profit_usd = EXCLUDED.structural_profit_usd,
                    fee_usd = EXCLUDED.fee_usd,
                    actor_ne_signer = EXCLUDED.actor_ne_signer,
                    has_flash_loan = EXCLUDED.has_flash_loan,
                    has_cyclic_arbitrage = EXCLUDED.has_cyclic_arbitrage,
                    classifier_version = EXCLUDED.classifier_version,
                    ingested_at = now()
                "#,
            )
            .bind(f.chain_id as i64)
            .bind(&f.tx_hash)
            .bind(f.block_number as i64)
            .bind(f.block_timestamp as i64)
            .bind(&f.signer)
            .bind(&f.actor)
            .bind(&f.tx_to)
            .bind(&f.intent)
            .bind(&f.intent_status)
            .bind(&f.primary_motifs)
            .bind(&f.behavioral_tags)
            .bind(&f.protocols)
            .bind(f.net_usd)
            .bind(f.realized_pnl_usd)
            .bind(f.structural_profit_usd)
            .bind(f.fee_usd)
            .bind(f.actor_ne_signer)
            .bind(f.has_flash_loan)
            .bind(f.has_cyclic_arbitrage)
            .bind(f.classifier_version as i32)
            .execute(&mut *tx)
            .await?;
            written += 1;
        }
        tx.commit().await?;
        Ok(written)
    }
}

/// Newline-delimited-JSON file sink for offline runs, corpus, and DB-less dev.
/// Appends one JSON object per fact; idempotency is the caller's concern (the
/// worker truncates per slice). Human-inspectable by design.
pub struct LocalFactSink {
    path: PathBuf,
    file: Mutex<std::fs::File>,
}

impl LocalFactSink {
    /// Create/truncate a JSONL file at `path`.
    pub fn create(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::File::create(&path)?;
        Ok(Self {
            path,
            file: Mutex::new(file),
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[async_trait]
impl TxFactSink for LocalFactSink {
    async fn write_batch(&self, facts: &[TxFact]) -> anyhow::Result<u64> {
        use std::io::Write;
        let mut file = self.file.lock().expect("fact sink file mutex");
        for f in facts {
            let line = serde_json::to_string(f)?;
            writeln!(file, "{line}")?;
        }
        file.flush()?;
        Ok(facts.len() as u64)
    }
}

/// Split a pipe-joined field into its non-empty parts.
fn split_pipe(value: &str) -> Vec<String> {
    value
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Split a comma-separated field (e.g. the `motifs` summary) into its parts.
fn split_commas(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse a [`DisplayMoney`] into a plain `f64`, or `None` when the figure was
/// unavailable (unpriced). Strips `$`, thousands separators, and stray symbols.
fn money_to_f64(money: &paralens_txn::presentation::economic::DisplayMoney) -> Option<f64> {
    if !money.available {
        return None;
    }
    let cleaned: String = money
        .text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    cleaned.parse::<f64>().ok()
}
