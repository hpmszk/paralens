//! Contract deployments from BigQuery (Phase 0 only).
//!
//! Reads successful `create` traces from the ethereum-etl public dataset
//! (`bigquery-public-data.crypto_ethereum`), whose schema is published with
//! ethereum-etl: `traces.status` is 1 only when the trace and every enclosing
//! call succeeded, and `output` of a create is the runtime code. This source
//! fills the `contracts` table only.
//!
//! Google's newer `goog_blockchain_ethereum_mainnet_us` dataset documents its
//! tables but not its columns. [`BigQuery::columns`] lists them, so the
//! mapping can be checked before anyone relies on that dataset.
//!
//! Every query is dry-run first and refused if it would scan more than the
//! configured byte limit; the real query also sets `maximumBytesBilled`, so
//! BigQuery itself enforces the cap.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use alloy_primitives::{Address, Bytes, B256};
use async_trait::async_trait;
use paralens_facts::{BlockRange, Contract, Coverage, FactBatch, Table};
use serde_json::{json, Value};

use crate::rpc::JsonRpc;
use crate::source::{Heads, Source, SourceError};

const API: &str = "https://bigquery.googleapis.com/bigquery/v2";

/// The ethereum-etl dataset.
pub const CRYPTO_ETHEREUM: &str = "bigquery-public-data.crypto_ethereum";

/// Columns this source reads, per table. Checked against `INFORMATION_SCHEMA` before use.
pub const REQUIRED_COLUMNS: &[(&str, &[&str])] = &[
    (
        "traces",
        &[
            "block_number",
            "block_hash",
            "block_timestamp",
            "transaction_index",
            "transaction_hash",
            "trace_address",
            "trace_type",
            "status",
            "from_address",
            "to_address",
            "input",
            "output",
        ],
    ),
    ("transactions", &["hash", "from_address", "block_timestamp"]),
];

/// A BigQuery REST client authenticated with an OAuth access token.
#[derive(Clone)]
pub struct BigQuery {
    http: reqwest::Client,
    project: String,
    token: String,
    max_bytes: u64,
}

impl std::fmt::Debug for BigQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BigQuery")
            .field("project", &self.project)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

/// One query result: column names and rows of nullable strings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub bytes_processed: u64,
}

impl ResultSet {
    fn index(&self, name: &str) -> Result<usize, SourceError> {
        self.columns
            .iter()
            .position(|c| c == name)
            .ok_or_else(|| SourceError::Invalid(format!("bigquery result has no column {name}")))
    }
}

/// A named query parameter (`@name` in SQL).
#[derive(Debug, Clone)]
pub struct Param {
    pub name: &'static str,
    pub kind: &'static str,
    pub value: String,
}

fn http_error(status: reqwest::StatusCode, body: &Value) -> SourceError {
    let message = body
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("no message");
    let text = format!("bigquery HTTP {status}: {message}");
    if status.is_server_error() || status.as_u16() == 429 {
        SourceError::Transport(text)
    } else {
        SourceError::Invalid(text)
    }
}

/// Parse the `rows` of a `jobs.query` / `getQueryResults` response.
fn parse_rows(body: &Value) -> Vec<Vec<Option<String>>> {
    body.get("rows")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    r.get("f")
                        .and_then(Value::as_array)
                        .map(|cells| {
                            cells
                                .iter()
                                .map(|c| c.get("v").and_then(Value::as_str).map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_columns(body: &Value) -> Vec<String> {
    body.pointer("/schema/fields")
        .and_then(Value::as_array)
        .map(|f| {
            f.iter()
                .filter_map(|c| c.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

impl BigQuery {
    /// `project` is the billing project; `max_bytes` caps every query.
    #[must_use]
    pub fn new(project: String, token: String, max_bytes: u64) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(120))
                .build()
                .expect("static client configuration"),
            project,
            token,
            max_bytes,
        }
    }

    async fn post(&self, body: &Value) -> Result<Value, SourceError> {
        let url = format!("{API}/projects/{}/queries", self.project);
        let resp = self
            .http
            .post(url)
            .bearer_auth(&self.token)
            .json(body)
            .send()
            .await
            .map_err(|e| SourceError::Transport(format!("bigquery: {}", e.without_url())))?;
        let status = resp.status();
        let value: Value = resp
            .json()
            .await
            .map_err(|e| SourceError::Transport(format!("bigquery: {}", e.without_url())))?;
        if !status.is_success() {
            return Err(http_error(status, &value));
        }
        Ok(value)
    }

    fn body(&self, sql: &str, params: &[Param], dry_run: bool) -> Value {
        json!({
            "query": sql,
            "useLegacySql": false,
            "dryRun": dry_run,
            "maximumBytesBilled": self.max_bytes.to_string(),
            "parameterMode": "NAMED",
            "queryParameters": params.iter().map(|p| json!({
                "name": p.name,
                "parameterType": {"type": p.kind},
                "parameterValue": {"value": p.value},
            })).collect::<Vec<_>>(),
            "timeoutMs": 60_000,
            "maxResults": 10_000,
        })
    }

    /// Bytes a query would scan, without running it.
    ///
    /// # Errors
    /// Returns an error when the dry run fails.
    pub async fn dry_run(&self, sql: &str, params: &[Param]) -> Result<u64, SourceError> {
        let v = self.post(&self.body(sql, params, true)).await?;
        v.get("totalBytesProcessed")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| SourceError::Invalid("dry run did not report bytes".into()))
    }

    /// Dry-run, check the byte limit, then run and page through all rows.
    ///
    /// # Errors
    /// Returns [`SourceError::Unsupported`] when the query would scan more
    /// than the limit, and query or transport errors otherwise.
    pub async fn query(&self, sql: &str, params: &[Param]) -> Result<ResultSet, SourceError> {
        let bytes = self.dry_run(sql, params).await?;
        if bytes > self.max_bytes {
            return Err(SourceError::Unsupported(format!(
                "query would scan {bytes} bytes, over the {} byte limit",
                self.max_bytes
            )));
        }
        let mut v = self.post(&self.body(sql, params, false)).await?;
        let job = v
            .pointer("/jobReference/jobId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let location = v
            .pointer("/jobReference/location")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut out = ResultSet {
            bytes_processed: bytes,
            ..ResultSet::default()
        };
        loop {
            let complete = v
                .get("jobComplete")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if complete {
                if out.columns.is_empty() {
                    out.columns = parse_columns(&v);
                }
                out.rows.extend(parse_rows(&v));
            }
            let token = v
                .get("pageToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if complete && token.is_none() {
                return Ok(out);
            }
            let job = job
                .as_deref()
                .ok_or_else(|| SourceError::Invalid("incomplete query without a job id".into()))?;
            let mut req = self
                .http
                .get(format!("{API}/projects/{}/queries/{job}", self.project))
                .bearer_auth(&self.token)
                .query(&[("maxResults", "10000"), ("timeoutMs", "60000")]);
            if let Some(loc) = &location {
                req = req.query(&[("location", loc.as_str())]);
            }
            if complete {
                if let Some(t) = &token {
                    req = req.query(&[("pageToken", t.as_str())]);
                }
            }
            let resp = req
                .send()
                .await
                .map_err(|e| SourceError::Transport(format!("bigquery: {}", e.without_url())))?;
            let status = resp.status();
            v = resp
                .json()
                .await
                .map_err(|e| SourceError::Transport(format!("bigquery: {}", e.without_url())))?;
            if !status.is_success() {
                return Err(http_error(status, &v));
            }
        }
    }

    /// Column names of `tables` in `dataset`, from `INFORMATION_SCHEMA.COLUMNS`.
    ///
    /// # Errors
    /// Returns query errors.
    pub async fn columns(
        &self,
        dataset: &str,
        tables: &[&str],
    ) -> Result<BTreeMap<String, BTreeSet<String>>, SourceError> {
        let sql = format!(
            "SELECT table_name, column_name FROM `{dataset}`.INFORMATION_SCHEMA.COLUMNS \
             WHERE table_name IN UNNEST(@tables) ORDER BY table_name, ordinal_position"
        );
        let body_tables: Vec<String> = tables.iter().map(|t| (*t).to_string()).collect();
        // Array parameters need their own shape.
        let mut body = self.body(&sql, &[], false);
        body["queryParameters"] = json!([{
            "name": "tables",
            "parameterType": {"type": "ARRAY", "arrayType": {"type": "STRING"}},
            "parameterValue": {"arrayValues": body_tables.iter().map(|t| json!({"value": t})).collect::<Vec<_>>()},
        }]);
        let v = self.post(&body).await?;
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for row in parse_rows(&v) {
            if let [Some(t), Some(c)] = row.as_slice() {
                out.entry(t.clone()).or_default().insert(c.clone());
            }
        }
        Ok(out)
    }
}

/// Columns in `REQUIRED_COLUMNS` that `found` lacks, as `table.column`.
#[must_use]
pub fn missing_columns(found: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut out = Vec::new();
    for (table, cols) in REQUIRED_COLUMNS {
        for col in *cols {
            if !found.get(*table).is_some_and(|s| s.contains(*col)) {
                out.push(format!("{table}.{col}"));
            }
        }
    }
    out
}

/// The deployment query: successful creates in a block range, joined to the
/// transaction sender. Timestamps bound both tables so their partitions prune.
#[must_use]
pub fn deployments_sql(dataset: &str) -> String {
    format!(
        "SELECT t.block_number, t.block_hash, t.transaction_index, t.transaction_hash, \
                t.trace_address, t.from_address, t.to_address, t.input, t.output, \
                tx.from_address AS deployer \
         FROM `{dataset}.traces` AS t \
         JOIN `{dataset}.transactions` AS tx ON tx.hash = t.transaction_hash \
         WHERE t.trace_type = 'create' AND t.status = 1 \
           AND t.block_number >= @start AND t.block_number < @end \
           AND t.block_timestamp BETWEEN TIMESTAMP_SECONDS(@ts_from) AND TIMESTAMP_SECONDS(@ts_to) \
           AND tx.block_timestamp BETWEEN TIMESTAMP_SECONDS(@ts_from) AND TIMESTAMP_SECONDS(@ts_to) \
         ORDER BY t.block_number, t.transaction_index, t.trace_address"
    )
}

fn parse_hex_bytes(s: &str) -> Result<Bytes, SourceError> {
    s.parse::<Bytes>()
        .map_err(|e| SourceError::Invalid(format!("bad hex from bigquery: {e}")))
}

/// Convert deployment rows into contract facts.
///
/// # Errors
/// Returns [`SourceError::Invalid`] on a malformed row.
pub fn contracts_from_rows(rs: &ResultSet) -> Result<Vec<Contract>, SourceError> {
    let col = |n: &str| rs.index(n);
    let (bn, bh, ti, th, ta, from, to, input, output, deployer) = (
        col("block_number")?,
        col("block_hash")?,
        col("transaction_index")?,
        col("transaction_hash")?,
        col("trace_address")?,
        col("from_address")?,
        col("to_address")?,
        col("input")?,
        col("output")?,
        col("deployer")?,
    );
    let mut out = Vec::new();
    for row in &rs.rows {
        let get = |i: usize| row.get(i).cloned().flatten();
        let req = |i: usize, what: &str| {
            get(i).ok_or_else(|| SourceError::Invalid(format!("deployment row without {what}")))
        };
        let invalid = |what: &str| SourceError::Invalid(format!("bad {what} from bigquery"));
        // ethereum-etl writes trace_address as comma-separated indexes; empty or NULL is the root.
        let trace_address: Vec<u32> = match get(ta) {
            Some(s) if !s.is_empty() => s
                .split(',')
                .map(|x| x.trim().parse().map_err(|_| invalid("trace_address")))
                .collect::<Result<_, _>>()?,
            _ => Vec::new(),
        };
        let address: Address = req(to, "to_address")?
            .parse()
            .map_err(|_| invalid("to_address"))?;
        let code = parse_hex_bytes(&get(output).unwrap_or_else(|| "0x".into()))?;
        let init = get(input).map(|s| parse_hex_bytes(&s)).transpose()?;
        out.push(Contract::new(
            req(bn, "block_number")?
                .parse()
                .map_err(|_| invalid("block_number"))?,
            req(bh, "block_hash")?
                .parse::<B256>()
                .map_err(|_| invalid("block_hash"))?,
            req(ti, "transaction_index")?
                .parse()
                .map_err(|_| invalid("transaction_index"))?,
            req(th, "transaction_hash")?
                .parse::<B256>()
                .map_err(|_| invalid("transaction_hash"))?,
            trace_address,
            address,
            req(deployer, "deployer")?
                .parse()
                .map_err(|_| invalid("deployer"))?,
            req(from, "from_address")?
                .parse()
                .map_err(|_| invalid("from_address"))?,
            code,
            init.as_ref().map(|b| b.as_ref()),
        ));
    }
    Ok(out)
}

/// Deployments for Ethereum mainnet from the ethereum-etl dataset.
pub struct BigQuerySource {
    bq: BigQuery,
    rpc: JsonRpc,
    dataset: String,
}

impl BigQuerySource {
    /// Check the RPC is Ethereum mainnet (the dataset's chain) and that the
    /// dataset still has every column this source reads.
    ///
    /// # Errors
    /// Returns an error on a chain mismatch or missing columns.
    pub async fn connect(
        bq: BigQuery,
        rpc_url: &str,
        dataset: Option<String>,
    ) -> Result<Self, SourceError> {
        let rpc = JsonRpc::new(rpc_url);
        let reported = rpc.chain_id().await?;
        paralens_verify::chain::check_reported_chain(1, reported).map_err(|e| {
            SourceError::Invalid(format!("the BigQuery source is Ethereum mainnet only: {e}"))
        })?;
        let dataset = dataset.unwrap_or_else(|| CRYPTO_ETHEREUM.to_string());
        let found = bq.columns(&dataset, &["traces", "transactions"]).await?;
        let missing = missing_columns(&found);
        if !missing.is_empty() {
            return Err(SourceError::Unsupported(format!(
                "{dataset} lacks columns this source reads: {}",
                missing.join(", ")
            )));
        }
        Ok(Self { bq, rpc, dataset })
    }
}

#[async_trait]
impl Source for BigQuerySource {
    fn name(&self) -> String {
        format!("bigquery:{}", self.dataset)
    }

    fn tables(&self) -> Vec<Table> {
        vec![Table::Contracts]
    }

    fn coverage(&self) -> Coverage {
        // Derived from traces, so factory deployments are included.
        Coverage { traces: true }
    }

    async fn chain_id(&self) -> Result<u64, SourceError> {
        self.rpc.chain_id().await
    }

    async fn heads(&self) -> Result<Heads, SourceError> {
        self.rpc.heads().await
    }

    async fn block_hash(&self, number: u64) -> Result<Option<B256>, SourceError> {
        self.rpc.block_hash(number).await
    }

    async fn fetch(&self, range: BlockRange) -> Result<FactBatch, SourceError> {
        let ts_from = self.rpc.block_timestamp(range.start).await?;
        let ts_to = self.rpc.block_timestamp(range.last()).await?;
        let params = [
            Param {
                name: "start",
                kind: "INT64",
                value: range.start.to_string(),
            },
            Param {
                name: "end",
                kind: "INT64",
                value: range.end.to_string(),
            },
            Param {
                name: "ts_from",
                kind: "INT64",
                value: ts_from.to_string(),
            },
            Param {
                name: "ts_to",
                kind: "INT64",
                value: ts_to.to_string(),
            },
        ];
        let rs = self
            .bq
            .query(&deployments_sql(&self.dataset), &params)
            .await?;
        let mut batch = FactBatch::new(range, &[Table::Contracts], self.coverage());
        batch.contracts = contracts_from_rows(&rs)?;
        batch.normalize();
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_query_rows_into_contracts() {
        let body = json!({
            "jobComplete": true,
            "schema": {"fields": [
                {"name": "block_number"}, {"name": "block_hash"}, {"name": "transaction_index"},
                {"name": "transaction_hash"}, {"name": "trace_address"}, {"name": "from_address"},
                {"name": "to_address"}, {"name": "input"}, {"name": "output"}, {"name": "deployer"}
            ]},
            "rows": [
                {"f": [{"v": "100"}, {"v": format!("0x{}", "11".repeat(32))}, {"v": "3"},
                       {"v": format!("0x{}", "aa".repeat(32))}, {"v": null},
                       {"v": "0x00000000000000000000000000000000000000f1"},
                       {"v": "0x00000000000000000000000000000000000000c1"},
                       {"v": "0x6080"}, {"v": "0x6001"},
                       {"v": "0x00000000000000000000000000000000000000f1"}]},
                {"f": [{"v": "100"}, {"v": format!("0x{}", "11".repeat(32))}, {"v": "4"},
                       {"v": format!("0x{}", "bb".repeat(32))}, {"v": "0,2"},
                       {"v": "0x00000000000000000000000000000000000000fa"},
                       {"v": "0x00000000000000000000000000000000000000c2"},
                       {"v": "0x"}, {"v": "0x"},
                       {"v": "0x00000000000000000000000000000000000000f2"}]}
            ]
        });
        let rs = ResultSet {
            columns: parse_columns(&body),
            rows: parse_rows(&body),
            bytes_processed: 0,
        };
        let c = contracts_from_rows(&rs).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].trace_address, Vec::<u32>::new());
        assert_eq!(c[0].factory, c[0].deployer, "top-level deployment");
        assert_eq!(c[1].trace_address, vec![0, 2]);
        assert_eq!(c[1].factory, Address::with_last_byte(0xfa));
        assert_eq!(c[1].deployer, Address::with_last_byte(0xf2));
        assert_eq!(
            c[1].code_hash,
            alloy_primitives::keccak256([]),
            "empty code is kept as a fact"
        );
    }

    #[test]
    fn reports_missing_columns() {
        let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (t, cols) in REQUIRED_COLUMNS {
            found.insert((*t).into(), cols.iter().map(|c| (*c).to_string()).collect());
        }
        assert!(missing_columns(&found).is_empty());
        found.get_mut("traces").unwrap().remove("status");
        assert_eq!(missing_columns(&found), vec!["traces.status".to_string()]);
    }

    #[test]
    fn deployment_sql_prunes_partitions_and_filters_failures() {
        let sql = deployments_sql(CRYPTO_ETHEREUM);
        assert!(sql.contains("t.status = 1"));
        assert!(sql.contains("t.block_timestamp BETWEEN"));
        assert!(sql.contains("tx.block_timestamp BETWEEN"));
        assert!(sql.contains("`bigquery-public-data.crypto_ethereum.traces`"));
    }
}
