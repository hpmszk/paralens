//! ClickHouse: DDL generated from the same column lists as the Parquet files,
//! and an idempotent loader (`docs/architecture/operations.md`).
//!
//! Every load is recorded in `_paralens_loads` with the partition's content
//! id. Loading the same partition again is a no-op; loading different
//! content for a partition already loaded is an error, which is the fact
//! store's immutability rule applied to the warehouse. Inserts also carry the
//! content id as `insert_deduplication_token`, so a retry after a crash
//! between the insert and its load record does not duplicate rows.

use std::time::Duration;

use paralens_decode::{Approval, ProxyUpgrade, TokenTransfer};
use paralens_facts::{Block, Column, Contract, Kind, Log, Manifest, Row, Trace, Transaction};
use paralens_features::{AddressActivity, ApprovedPull, ContractActivity};

/// A table the warehouse holds, with its sort and partition keys.
#[derive(Debug, Clone, Copy)]
pub struct TableSpec {
    /// Which dataset the table belongs to: `facts`, `decoded` or `features`.
    pub dataset: &'static str,
    pub name: &'static str,
    pub columns: &'static [Column],
    pub order_by: &'static [&'static str],
    /// Block-number column used for the partition key.
    pub block_column: &'static str,
}

const fn spec<R: Row>(
    dataset: &'static str,
    order_by: &'static [&'static str],
    block_column: &'static str,
    columns: &'static [Column],
) -> TableSpec {
    TableSpec {
        dataset,
        name: R::TABLE,
        columns,
        order_by,
        block_column,
    }
}

/// Every table, in load order.
#[must_use]
pub fn tables() -> Vec<TableSpec> {
    vec![
        spec::<Block>("facts", &["block_number"], "block_number", Block::columns()),
        spec::<Transaction>(
            "facts",
            &["block_number", "tx_index"],
            "block_number",
            Transaction::columns(),
        ),
        spec::<Log>(
            "facts",
            &["block_number", "log_index"],
            "block_number",
            Log::columns(),
        ),
        spec::<Trace>(
            "facts",
            &["block_number", "tx_hash", "trace_address"],
            "block_number",
            Trace::columns(),
        ),
        spec::<Contract>(
            "facts",
            &["address", "block_number"],
            "block_number",
            Contract::columns(),
        ),
        spec::<TokenTransfer>(
            "decoded",
            &["token", "block_number", "log_index", "batch_index"],
            "block_number",
            TokenTransfer::columns(),
        ),
        spec::<Approval>(
            "decoded",
            &["spender", "block_number", "log_index"],
            "block_number",
            Approval::columns(),
        ),
        spec::<ProxyUpgrade>(
            "decoded",
            &["proxy", "block_number", "log_index"],
            "block_number",
            ProxyUpgrade::columns(),
        ),
        spec::<ContractActivity>(
            "features",
            &["address", "first_block"],
            "first_block",
            ContractActivity::columns(),
        ),
        spec::<AddressActivity>(
            "features",
            &["address", "first_block"],
            "first_block",
            AddressActivity::columns(),
        ),
        spec::<ApprovedPull>(
            "features",
            &["spender", "block_number", "log_index", "batch_index"],
            "block_number",
            ApprovedPull::columns(),
        ),
    ]
}

/// The ClickHouse type for a column kind.
#[must_use]
pub fn clickhouse_type(kind: Kind) -> &'static str {
    match kind {
        Kind::U64 => "UInt64",
        Kind::U32 => "UInt32",
        Kind::Bool => "Bool",
        Kind::Address => "FixedString(20)",
        Kind::Hash => "FixedString(32)",
        Kind::Bytes | Kind::Str | Kind::U256 => "String",
        Kind::U32List => "Array(UInt32)",
    }
}

fn quote(ident: &str) -> String {
    format!("`{}`", ident.replace('`', "``"))
}

/// `CREATE TABLE` for one table. Tables are per chain: `<table>_<chain_id>`.
#[must_use]
pub fn create_table(db: &str, chain_id: u64, t: &TableSpec) -> String {
    let cols: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            let ty = clickhouse_type(c.kind);
            // Arrays cannot be Nullable in ClickHouse; ours are never optional.
            let ty = if c.nullable && c.kind != Kind::U32List {
                format!("Nullable({ty})")
            } else {
                ty.to_string()
            };
            format!("    {} {ty}", quote(c.name))
        })
        .collect();
    // Sort keys cannot be Nullable; wrap optional ones.
    let order: Vec<String> = t
        .order_by
        .iter()
        .map(|k| {
            let nullable = t.columns.iter().any(|c| c.name == *k && c.nullable);
            if nullable {
                format!("ifNull({}, '')", quote(k))
            } else {
                quote(k)
            }
        })
        .collect();
    format!(
        "CREATE TABLE IF NOT EXISTS {}.{} (\n{}\n) ENGINE = MergeTree\nPARTITION BY intDiv({}, 1000000)\nORDER BY ({})\nSETTINGS non_replicated_deduplication_window = 10000, allow_nullable_key = 1",
        quote(db),
        quote(&format!("{}_{chain_id}", t.name)),
        cols.join(",\n"),
        quote(t.block_column),
        order.join(", ")
    )
}

/// A view exposing every 256-bit decimal column as `UInt256`.
#[must_use]
pub fn create_u256_view(db: &str, chain_id: u64, t: &TableSpec) -> Option<String> {
    let wide: Vec<&Column> = t.columns.iter().filter(|c| c.kind == Kind::U256).collect();
    if wide.is_empty() {
        return None;
    }
    let extra: Vec<String> = wide
        .iter()
        .map(|c| {
            format!(
                "toUInt256OrNull({}) AS {}",
                quote(c.name),
                quote(&format!("{}_u256", c.name))
            )
        })
        .collect();
    Some(format!(
        "CREATE VIEW IF NOT EXISTS {}.{} AS SELECT *, {} FROM {}.{}",
        quote(db),
        quote(&format!("{}_{chain_id}_v", t.name)),
        extra.join(", "),
        quote(db),
        quote(&format!("{}_{chain_id}", t.name))
    ))
}

/// The load ledger and the findings table.
#[must_use]
pub fn create_support_tables(db: &str) -> Vec<String> {
    vec![
        format!("CREATE DATABASE IF NOT EXISTS {}", quote(db)),
        format!(
            "CREATE TABLE IF NOT EXISTS {}.`_paralens_loads` (\n    `dataset` String,\n    `table` String,\n    `chain_id` UInt64,\n    `start` UInt64,\n    `end` UInt64,\n    `content_id` String,\n    `rows` UInt64,\n    `loaded_at` DateTime DEFAULT now()\n) ENGINE = ReplacingMergeTree\nORDER BY (`dataset`, `table`, `chain_id`, `start`)",
            quote(db)
        ),
        format!(
            "CREATE TABLE IF NOT EXISTS {}.`findings` (\n    `finding_id` String,\n    `chain_id` UInt64,\n    `address` String,\n    `family` String,\n    `basis` String,\n    `confidence_bp` Nullable(UInt16),\n    `job` String,\n    `version` String,\n    `as_of_block` UInt64,\n    `evidence` String,\n    `capabilities` Array(String)\n) ENGINE = ReplacingMergeTree\nORDER BY (`chain_id`, `address`, `job`, `version`, `finding_id`)",
            quote(db)
        ),
        // Tables made before capabilities existed gain the column; a no-op
        // on new ones.
        format!(
            "ALTER TABLE {}.`findings` ADD COLUMN IF NOT EXISTS `capabilities` Array(String)",
            quote(db)
        ),
    ]
}

/// The full schema for a chain.
#[must_use]
pub fn ddl(db: &str, chain_id: u64) -> Vec<String> {
    let mut out = create_support_tables(db);
    for t in tables() {
        out.push(create_table(db, chain_id, &t));
        out.extend(create_u256_view(db, chain_id, &t));
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum WarehouseError {
    #[error("clickhouse: {0}")]
    Http(String),
    #[error("{table} {start}..{end} was loaded with content {loaded}, the file now has {file}; facts are never rewritten")]
    Conflict {
        table: String,
        start: u64,
        end: u64,
        loaded: String,
        file: String,
    },
    #[error("io: {0}")]
    Io(String),
}

/// ClickHouse over HTTP.
pub struct ClickHouse {
    http: reqwest::Client,
    url: String,
    user: Option<String>,
    password: Option<String>,
    pub database: String,
}

impl std::fmt::Debug for ClickHouse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClickHouse")
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl ClickHouse {
    #[must_use]
    pub fn new(url: &str, database: &str, user: Option<String>, password: Option<String>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(600))
                .build()
                .expect("static client configuration"),
            url: url.trim_end_matches('/').to_string(),
            user,
            password,
            database: database.to_string(),
        }
    }

    async fn send(
        &self,
        query: &str,
        body: Vec<u8>,
        settings: &[(&str, &str)],
    ) -> Result<String, WarehouseError> {
        // A statement with no data goes in the body (ClickHouse refuses a
        // POST without Content-Length); with data, the statement is the
        // `query` parameter and the data is the body.
        let (mut req, body) = if body.is_empty() {
            (
                self.http.post(format!("{}/", self.url)),
                query.as_bytes().to_vec(),
            )
        } else {
            (
                self.http
                    .post(format!("{}/", self.url))
                    .query(&[("query", query)]),
                body,
            )
        };
        for (k, v) in settings {
            req = req.query(&[(k, v)]);
        }
        if let Some(u) = &self.user {
            req = req.header("X-ClickHouse-User", u);
        }
        if let Some(p) = &self.password {
            req = req.header("X-ClickHouse-Key", p);
        }
        let resp = req
            .body(body)
            .send()
            .await
            .map_err(|e| WarehouseError::Http(e.without_url().to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| WarehouseError::Http(e.without_url().to_string()))?;
        if !status.is_success() {
            return Err(WarehouseError::Http(format!(
                "HTTP {status}: {}",
                text.trim()
            )));
        }
        Ok(text)
    }

    /// Run a statement with no result.
    ///
    /// # Errors
    /// Returns ClickHouse errors.
    pub async fn execute(&self, sql: &str) -> Result<(), WarehouseError> {
        self.send(sql, Vec::new(), &[]).await.map(|_| ())
    }

    /// Run a query returning `TabSeparated` text.
    ///
    /// # Errors
    /// Returns ClickHouse errors.
    pub async fn query(&self, sql: &str) -> Result<String, WarehouseError> {
        self.send(sql, Vec::new(), &[]).await
    }

    /// Create the database, support tables, and every table for `chain_id`.
    ///
    /// # Errors
    /// Returns ClickHouse errors.
    pub async fn migrate(&self, chain_id: u64) -> Result<(), WarehouseError> {
        for stmt in ddl(&self.database, chain_id) {
            self.execute(&stmt).await?;
        }
        Ok(())
    }

    async fn loaded_content(
        &self,
        dataset: &str,
        table: &str,
        chain_id: u64,
        start: u64,
    ) -> Result<Option<String>, WarehouseError> {
        let sql = format!(
            "SELECT content_id FROM {}.`_paralens_loads` FINAL WHERE dataset = '{}' AND table = '{}' AND chain_id = {chain_id} AND start = {start} FORMAT TabSeparated",
            quote(&self.database),
            dataset.replace('\'', ""),
            table.replace('\'', "")
        );
        let text = self.query(&sql).await?;
        Ok(text
            .lines()
            .next()
            .map(str::to_string)
            .filter(|s| !s.is_empty()))
    }

    /// Load one partition file, once.
    ///
    /// Returns `false` when the identical partition was already loaded.
    ///
    /// # Errors
    /// Returns [`WarehouseError::Conflict`] when different content was loaded before.
    pub async fn load_partition(
        &self,
        t: &TableSpec,
        manifest: &Manifest,
        parquet: Vec<u8>,
    ) -> Result<bool, WarehouseError> {
        if let Some(loaded) = self
            .loaded_content(t.dataset, t.name, manifest.chain_id, manifest.start)
            .await?
        {
            if loaded == manifest.content_id {
                return Ok(false);
            }
            return Err(WarehouseError::Conflict {
                table: t.name.into(),
                start: manifest.start,
                end: manifest.end,
                loaded,
                file: manifest.content_id.clone(),
            });
        }
        let insert = format!(
            "INSERT INTO {}.{} FORMAT Parquet",
            quote(&self.database),
            quote(&format!("{}_{}", t.name, manifest.chain_id))
        );
        self.send(
            &insert,
            parquet,
            &[("insert_deduplication_token", manifest.content_id.as_str())],
        )
        .await?;
        let record = format!(
            "INSERT INTO {}.`_paralens_loads` (dataset, table, chain_id, start, end, content_id, rows) VALUES ('{}', '{}', {}, {}, {}, '{}', {})",
            quote(&self.database),
            t.dataset,
            t.name,
            manifest.chain_id,
            manifest.start,
            manifest.end,
            manifest.content_id.replace('\'', ""),
            manifest.rows
        );
        self.execute(&record).await?;
        Ok(true)
    }

    /// Load findings (canonical JSON objects) into the `findings` table.
    ///
    /// # Errors
    /// Returns ClickHouse errors.
    pub async fn load_findings(
        &self,
        findings: &[paralens_findings::Finding],
    ) -> Result<usize, WarehouseError> {
        if findings.is_empty() {
            return Ok(0);
        }
        let mut body = Vec::new();
        for f in findings {
            let (basis, confidence) = match f.basis() {
                paralens_findings::Basis::Observed => ("observed", None),
                paralens_findings::Basis::Inferred { confidence } => {
                    ("inferred", Some(confidence.bp()))
                }
            };
            let row = serde_json::json!({
                "finding_id": f.id().as_str(),
                "chain_id": f.subject().chain_id,
                "address": f.subject().address.to_string().to_lowercase(),
                "family": f.family().as_str(),
                "basis": basis,
                "confidence_bp": confidence,
                "job": f.producer().job,
                "version": f.producer().version,
                "as_of_block": f.as_of_block(),
                "evidence": serde_json::to_string(f.evidence()).unwrap_or_default(),
                "capabilities": f.capabilities().iter().map(|c| c.as_str()).collect::<Vec<_>>(),
            });
            body.extend(serde_json::to_vec(&row).unwrap_or_default());
            body.push(b'\n');
        }
        let insert = format!(
            "INSERT INTO {}.`findings` FORMAT JSONEachRow",
            quote(&self.database)
        );
        self.send(&insert, body, &[]).await?;
        Ok(findings.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ddl_matches_the_parquet_columns() {
        let blocks = tables().into_iter().find(|t| t.name == "blocks").unwrap();
        let sql = create_table("paralens", 1, &blocks);
        assert!(
            sql.contains("CREATE TABLE IF NOT EXISTS `paralens`.`blocks_1`"),
            "{sql}"
        );
        assert!(sql.contains("`block_hash` FixedString(32)"));
        assert!(sql.contains("`base_fee_per_gas` Nullable(String)"));
        assert!(sql.contains("PARTITION BY intDiv(`block_number`, 1000000)"));
        for c in Block::columns() {
            assert!(sql.contains(&format!("`{}`", c.name)), "missing {}", c.name);
        }
    }

    #[test]
    fn nullable_sort_keys_and_arrays_are_handled() {
        let traces = tables().into_iter().find(|t| t.name == "traces").unwrap();
        let sql = create_table("db", 8453, &traces);
        assert!(sql.contains("`trace_address` Array(UInt32)"));
        assert!(sql.contains("ifNull(`tx_hash`, '')"), "{sql}");
        let view = create_u256_view("db", 8453, &traces).unwrap();
        assert!(view.contains("toUInt256OrNull(`value`) AS `value_u256`"));
    }

    #[test]
    fn every_table_has_its_keys() {
        for t in tables() {
            for k in t.order_by.iter().chain(std::iter::once(&t.block_column)) {
                assert!(
                    t.columns.iter().any(|c| c.name == *k),
                    "{} lacks key {k}",
                    t.name
                );
            }
        }
        let views = tables()
            .iter()
            .filter(|t| create_u256_view("db", 1, t).is_some())
            .count();
        assert_eq!(
            views, 6,
            "blocks, transactions, traces, token_transfers, approvals, approved_pulls"
        );
        // database, load ledger, findings and its capabilities column
        assert_eq!(ddl("db", 1).len(), 4 + tables().len() + views);
    }
}
