//! Import cryo Parquet output (Phase 1: cryo reading our own Reth node).
//!
//! Column names follow cryo's dataset definitions (`crates/freeze/src/datasets/`
//! in paradigmxyz/cryo). Differences handled here:
//!
//! - Binary columns may be raw bytes (default) or hex strings (`--hex`).
//! - 256-bit values may be split by `--u256-types` into `<name>_binary`,
//!   `<name>_string` and `<name>_f64`. Only lossless forms are read; a value
//!   available only as `f64` is refused.
//! - `trace_address` is a `_`-joined string.
//! - Contracts are derived from traces, the same way as every other source.
//!   cryo's own `contracts` dataset is used only without traces, with code
//!   hashes recomputed (its hash columns appear to be swapped).
//!
//! Block and log rows that lack `block_hash` take it from the blocks dataset.
//! The import needs `blocks` and `transactions`; `logs`, `traces` and
//! `contracts` are optional.

use std::collections::BTreeMap;
use std::path::Path;

use alloy_primitives::{Address, Bytes, B256, U256};
use arrow::array::{
    Array, BinaryArray, BooleanArray, Int32Array, Int64Array, LargeBinaryArray, LargeStringArray,
    RecordBatch, StringArray, UInt32Array, UInt64Array,
};
use paralens_facts::columnar::read_parquet_batches;
use paralens_facts::{
    Block, BlockRange, CallType, Contract, Coverage, FactBatch, Log, Table, Trace, TraceKind,
    Transaction,
};

use crate::derive::contracts_from_traces;

#[derive(Debug, thiserror::Error)]
pub enum CryoError {
    #[error("io: {0}")]
    Io(String),
    #[error("{file}: {reason}")]
    File { file: String, reason: String },
    #[error("{0}")]
    Missing(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dataset {
    Blocks,
    Transactions,
    Logs,
    Traces,
    Contracts,
}

fn detect(batch: &RecordBatch) -> Option<Dataset> {
    let has = |n: &str| batch.schema().index_of(n).is_ok();
    if has("contract_address") && has("deployer") {
        Some(Dataset::Contracts)
    } else if has("action_type") {
        Some(Dataset::Traces)
    } else if has("topic0") {
        Some(Dataset::Logs)
    } else if has("nonce") && has("transaction_hash") {
        Some(Dataset::Transactions)
    } else if has("parent_hash") && has("timestamp") {
        Some(Dataset::Blocks)
    } else {
        None
    }
}

/// Typed cell access tolerant of cryo's encodings.
struct Cells<'a> {
    batch: &'a RecordBatch,
    row: usize,
    file: &'a str,
}

impl Cells<'_> {
    fn err(&self, reason: String) -> CryoError {
        CryoError::File {
            file: self.file.to_string(),
            reason,
        }
    }

    fn col(&self, name: &str) -> Option<&dyn Array> {
        let i = self.batch.schema().index_of(name).ok()?;
        let a = self.batch.column(i).as_ref();
        (!a.is_null(self.row)).then_some(a)
    }

    fn has(&self, name: &str) -> bool {
        self.batch.schema().index_of(name).is_ok()
    }

    fn opt_u64(&self, name: &str) -> Result<Option<u64>, CryoError> {
        let Some(a) = self.col(name) else {
            return Ok(None);
        };
        let any = a.as_any();
        let v = if let Some(x) = any.downcast_ref::<UInt64Array>() {
            x.value(self.row)
        } else if let Some(x) = any.downcast_ref::<UInt32Array>() {
            u64::from(x.value(self.row))
        } else if let Some(x) = any.downcast_ref::<Int64Array>() {
            u64::try_from(x.value(self.row)).map_err(|_| self.err(format!("{name} is negative")))?
        } else if let Some(x) = any.downcast_ref::<Int32Array>() {
            u64::try_from(x.value(self.row)).map_err(|_| self.err(format!("{name} is negative")))?
        } else {
            return Err(self.err(format!("{name} has type {}", a.data_type())));
        };
        Ok(Some(v))
    }

    fn u64(&self, name: &str) -> Result<u64, CryoError> {
        self.opt_u64(name)?.ok_or_else(|| {
            self.err(format!(
                "missing column {name} (add it with cryo --include-columns)"
            ))
        })
    }

    fn u32(&self, name: &str) -> Result<u32, CryoError> {
        u32::try_from(self.u64(name)?).map_err(|_| self.err(format!("{name} out of range")))
    }

    fn opt_bytes(&self, name: &str) -> Result<Option<Vec<u8>>, CryoError> {
        let Some(a) = self.col(name) else {
            return Ok(None);
        };
        let any = a.as_any();
        if let Some(x) = any.downcast_ref::<BinaryArray>() {
            return Ok(Some(x.value(self.row).to_vec()));
        }
        if let Some(x) = any.downcast_ref::<LargeBinaryArray>() {
            return Ok(Some(x.value(self.row).to_vec()));
        }
        let text = if let Some(x) = any.downcast_ref::<StringArray>() {
            x.value(self.row).to_string()
        } else if let Some(x) = any.downcast_ref::<LargeStringArray>() {
            x.value(self.row).to_string()
        } else {
            return Err(self.err(format!("{name} has type {}", a.data_type())));
        };
        let hex = text.strip_prefix("0x").unwrap_or(&text);
        alloy_primitives::hex::decode(hex)
            .map(Some)
            .map_err(|e| self.err(format!("{name} is not hex: {e}")))
    }

    fn opt_fixed<const N: usize>(&self, name: &str) -> Result<Option<[u8; N]>, CryoError> {
        self.opt_bytes(name)?
            .map(|b| {
                <[u8; N]>::try_from(b.as_slice())
                    .map_err(|_| self.err(format!("{name} is {} bytes, expected {N}", b.len())))
            })
            .transpose()
    }

    fn opt_address(&self, name: &str) -> Result<Option<Address>, CryoError> {
        Ok(self.opt_fixed::<20>(name)?.map(Address::from))
    }

    fn address(&self, name: &str) -> Result<Address, CryoError> {
        self.opt_address(name)?
            .ok_or_else(|| self.err(format!("missing column {name}")))
    }

    fn opt_hash(&self, name: &str) -> Result<Option<B256>, CryoError> {
        Ok(self.opt_fixed::<32>(name)?.map(B256::from))
    }

    fn hash(&self, name: &str) -> Result<B256, CryoError> {
        self.opt_hash(name)?
            .ok_or_else(|| self.err(format!("missing column {name}")))
    }

    fn opt_str(&self, name: &str) -> Result<Option<String>, CryoError> {
        let Some(a) = self.col(name) else {
            return Ok(None);
        };
        let any = a.as_any();
        if let Some(x) = any.downcast_ref::<StringArray>() {
            return Ok(Some(x.value(self.row).to_string()));
        }
        if let Some(x) = any.downcast_ref::<LargeStringArray>() {
            return Ok(Some(x.value(self.row).to_string()));
        }
        Err(self.err(format!("{name} has type {}", a.data_type())))
    }

    fn opt_bool(&self, name: &str) -> Result<Option<bool>, CryoError> {
        let Some(a) = self.col(name) else {
            return Ok(None);
        };
        a.as_any()
            .downcast_ref::<BooleanArray>()
            .map(|x| Some(x.value(self.row)))
            .ok_or_else(|| self.err(format!("{name} has type {}", a.data_type())))
    }

    /// A 256-bit value from `name`, `name_string` or `name_binary`.
    fn opt_u256(&self, name: &str) -> Result<Option<U256>, CryoError> {
        for candidate in [
            name.to_string(),
            format!("{name}_string"),
            format!("{name}_binary"),
        ] {
            if !self.has(&candidate) {
                continue;
            }
            let Some(a) = self.col(&candidate) else {
                return Ok(None);
            };
            let any = a.as_any();
            if any.is::<StringArray>() || any.is::<LargeStringArray>() {
                let s = self.opt_str(&candidate)?.unwrap_or_default();
                return s
                    .parse::<U256>()
                    .map(Some)
                    .map_err(|e| self.err(format!("{candidate}: {e}")));
            }
            if any.is::<BinaryArray>() || any.is::<LargeBinaryArray>() {
                let b = self.opt_bytes(&candidate)?.unwrap_or_default();
                if b.len() > 32 {
                    return Err(self.err(format!("{candidate} wider than 32 bytes")));
                }
                return Ok(Some(U256::from_be_slice(&b)));
            }
            if let Some(v) = self.opt_u64(&candidate).ok().flatten() {
                return Ok(Some(U256::from(v)));
            }
        }
        if self.has(&format!("{name}_f64")) {
            return Err(self.err(format!(
                "{name} is only available as f64, which is lossy; rerun cryo with --u256-types string"
            )));
        }
        Ok(None)
    }
}

fn parse_trace_address(s: &str) -> Result<Vec<u32>, String> {
    if s.is_empty() {
        return Ok(Vec::new());
    }
    s.split('_')
        .map(|x| {
            x.parse::<u32>()
                .map_err(|_| format!("bad trace_address {s:?}"))
        })
        .collect()
}

/// Everything read from a cryo output directory.
#[derive(Debug, Clone, Default)]
pub struct CryoImport {
    pub batch: FactBatch,
    pub files: usize,
}

/// Read every `*.parquet` file under `dir` (recursively) into one batch.
///
/// The batch range spans the blocks found; write it partition by partition
/// with [`FactBatch::slice`].
///
/// # Errors
/// Returns an error on unreadable files, unknown datasets, missing required
/// datasets or columns, or rows that reference blocks not in the import.
pub fn read_dir(dir: &Path) -> Result<CryoImport, CryoError> {
    let mut files = Vec::new();
    collect(dir, &mut files)?;
    files.sort();
    let mut blocks = Vec::new();
    let mut txs = Vec::new();
    let mut logs = Vec::new();
    let mut traces = Vec::new();
    let mut contracts = Vec::new();
    let mut seen: Vec<Dataset> = Vec::new();
    // Rows with no block hash are completed once all blocks are read.
    let mut pending_hash: Vec<(Dataset, usize)> = Vec::new();

    for path in &files {
        let file = path.display().to_string();
        let bytes = std::fs::read(path).map_err(|e| CryoError::Io(format!("{file}: {e}")))?;
        let batches = read_parquet_batches(bytes).map_err(|e| CryoError::File {
            file: file.clone(),
            reason: e.to_string(),
        })?;
        for batch in &batches {
            let Some(kind) = detect(batch) else {
                return Err(CryoError::File {
                    file: file.clone(),
                    reason: "not a cryo blocks/transactions/logs/traces/contracts file".into(),
                });
            };
            if !seen.contains(&kind) {
                seen.push(kind);
            }
            for row in 0..batch.num_rows() {
                let c = Cells {
                    batch,
                    row,
                    file: &file,
                };
                match kind {
                    Dataset::Blocks => blocks.push(Block {
                        block_number: c.u64("block_number")?,
                        block_hash: c.hash("block_hash")?,
                        parent_hash: c.hash("parent_hash")?,
                        timestamp: c.u64("timestamp")?,
                        miner: c.address("author")?,
                        gas_used: c.u64("gas_used")?,
                        gas_limit: c.u64("gas_limit")?,
                        base_fee_per_gas: c.opt_u256("base_fee_per_gas")?,
                        tx_count: 0, // filled from transactions below
                    }),
                    Dataset::Transactions => {
                        let block_hash = c.opt_hash("block_hash")?;
                        if block_hash.is_none() {
                            pending_hash.push((kind, txs.len()));
                        }
                        txs.push(Transaction {
                            block_number: c.u64("block_number")?,
                            block_hash: block_hash.unwrap_or_default(),
                            tx_index: c.u32("transaction_index")?,
                            tx_hash: c.hash("transaction_hash")?,
                            from: c.address("from_address")?,
                            to: c.opt_address("to_address")?,
                            value: c
                                .opt_u256("value")?
                                .ok_or_else(|| c.err("missing column value".into()))?,
                            input: Bytes::from(c.opt_bytes("input")?.unwrap_or_default()),
                            nonce: c.u64("nonce")?,
                            gas_limit: c.u64("gas_limit")?,
                            gas_price: c.opt_u256("gas_price")?,
                            tx_type: u32::try_from(c.opt_u64("transaction_type")?.unwrap_or(0))
                                .map_err(|_| c.err("transaction_type out of range".into()))?,
                            status: c.opt_bool("success")?,
                            gas_used: c.opt_u64("gas_used")?,
                            contract_address: None, // derived below when traces are present
                        });
                    }
                    Dataset::Logs => {
                        let block_hash = c.opt_hash("block_hash")?;
                        if block_hash.is_none() {
                            pending_hash.push((kind, logs.len()));
                        }
                        logs.push(Log {
                            block_number: c.u64("block_number")?,
                            block_hash: block_hash.unwrap_or_default(),
                            tx_index: c.u32("transaction_index")?,
                            tx_hash: c.hash("transaction_hash")?,
                            log_index: c.u32("log_index")?,
                            address: c.address("address")?,
                            topic0: c.opt_hash("topic0")?,
                            topic1: c.opt_hash("topic1")?,
                            topic2: c.opt_hash("topic2")?,
                            topic3: c.opt_hash("topic3")?,
                            data: Bytes::from(c.opt_bytes("data")?.unwrap_or_default()),
                        });
                    }
                    Dataset::Traces => {
                        let kind_text = c.opt_str("action_type")?.unwrap_or_default();
                        let tk = TraceKind::parse(&kind_text)
                            .ok_or_else(|| c.err(format!("unknown action_type {kind_text:?}")))?;
                        let call_type = match tk {
                            TraceKind::Create => Some(CallType::Create),
                            TraceKind::Call => c
                                .opt_str("action_call_type")?
                                .as_deref()
                                .and_then(CallType::parse),
                            _ => None,
                        };
                        let bytes = |n: &str| c.opt_bytes(n).map(|o| o.map(Bytes::from));
                        let (to, input, output, value) = match tk {
                            TraceKind::Create => (
                                c.opt_address("result_address")?,
                                bytes("action_init")?,
                                bytes("result_code")?,
                                c.opt_u256("action_value")?,
                            ),
                            TraceKind::Call => (
                                c.opt_address("action_to")?,
                                bytes("action_input")?,
                                bytes("result_output")?,
                                c.opt_u256("action_value")?,
                            ),
                            TraceKind::Selfdestruct => (
                                c.opt_address("action_refund_address")?,
                                None,
                                None,
                                c.opt_u256("action_balance")?,
                            ),
                            TraceKind::Reward => (
                                c.opt_address("action_author")?,
                                None,
                                None,
                                c.opt_u256("action_value")?,
                            ),
                        };
                        let from = match tk {
                            TraceKind::Selfdestruct => c
                                .opt_address("action_address")?
                                .or(c.opt_address("action_from")?),
                            TraceKind::Reward => None,
                            _ => c.opt_address("action_from")?,
                        };
                        traces.push(Trace {
                            block_number: c.u64("block_number")?,
                            block_hash: c.hash("block_hash")?,
                            tx_index: c
                                .opt_u64("transaction_index")?
                                .map(|v| {
                                    u32::try_from(v)
                                        .map_err(|_| c.err("transaction_index out of range".into()))
                                })
                                .transpose()?,
                            tx_hash: c.opt_hash("transaction_hash")?,
                            trace_address: parse_trace_address(
                                &c.opt_str("trace_address")?.unwrap_or_default(),
                            )
                            .map_err(|e| c.err(e))?,
                            subtraces: u32::try_from(c.opt_u64("subtraces")?.unwrap_or(0))
                                .map_err(|_| c.err("subtraces out of range".into()))?,
                            kind: tk,
                            call_type,
                            from,
                            to,
                            value: value.unwrap_or_default(),
                            input,
                            output,
                            gas_used: c.opt_u64("result_gas_used")?,
                            error: c.opt_str("error")?,
                        });
                    }
                    Dataset::Contracts => {
                        let code = Bytes::from(c.opt_bytes("code")?.unwrap_or_default());
                        let init = c.opt_bytes("init_code")?;
                        let deployer = c.address("deployer")?;
                        contracts.push(Contract::new(
                            c.u64("block_number")?,
                            c.hash("block_hash")?,
                            c.u32("transaction_index").or_else(|_| c.u32("tx_index"))?,
                            c.hash("transaction_hash")?,
                            Vec::new(),
                            c.address("contract_address")?,
                            deployer,
                            c.opt_address("factory")?.unwrap_or(deployer),
                            code,
                            init.as_deref(),
                        ));
                    }
                }
            }
        }
    }
    for needed in [Dataset::Blocks, Dataset::Transactions] {
        if !seen.contains(&needed) {
            return Err(CryoError::Missing(format!(
                "the import needs cryo's {needed:?} dataset; none found under {}",
                dir.display()
            )));
        }
    }
    let hashes: BTreeMap<u64, B256> = blocks
        .iter()
        .map(|b| (b.block_number, b.block_hash))
        .collect();
    let lookup = |n: u64| {
        hashes.get(&n).copied().ok_or_else(|| {
            CryoError::Missing(format!("rows for block {n} but no block {n} in the import"))
        })
    };
    for (kind, i) in pending_hash {
        match kind {
            Dataset::Transactions => txs[i].block_hash = lookup(txs[i].block_number)?,
            Dataset::Logs => logs[i].block_hash = lookup(logs[i].block_number)?,
            _ => {}
        }
    }
    let mut counts: BTreeMap<u64, u32> = BTreeMap::new();
    for t in &txs {
        *counts.entry(t.block_number).or_default() += 1;
    }
    for b in &mut blocks {
        b.tx_count = counts.get(&b.block_number).copied().unwrap_or(0);
    }
    let has_traces = seen.contains(&Dataset::Traces);
    if has_traces {
        contracts = contracts_from_traces(&txs, &traces);
        // A top-level create's address is the transaction's contract address.
        let roots: BTreeMap<(u64, u32), Address> = contracts
            .iter()
            .filter(|c| c.trace_address.is_empty())
            .map(|c| ((c.block_number, c.tx_index), c.address))
            .collect();
        for t in &mut txs {
            if t.to.is_none() {
                t.contract_address = roots.get(&(t.block_number, t.tx_index)).copied();
            }
        }
    }
    let (Some(first), Some(last)) = (
        blocks.iter().map(|b| b.block_number).min(),
        blocks.iter().map(|b| b.block_number).max(),
    ) else {
        return Err(CryoError::Missing("the blocks dataset is empty".into()));
    };
    let mut tables = vec![Table::Blocks, Table::Transactions];
    if seen.contains(&Dataset::Logs) {
        tables.push(Table::Logs);
    }
    if has_traces {
        tables.push(Table::Traces);
    }
    if has_traces || seen.contains(&Dataset::Contracts) {
        tables.push(Table::Contracts);
    }
    let mut batch = FactBatch::new(
        BlockRange::new(first, last + 1),
        &tables,
        Coverage { traces: has_traces },
    );
    batch.blocks = blocks;
    batch.transactions = txs;
    batch.logs = logs;
    batch.traces = traces;
    batch.contracts = contracts;
    batch.normalize();
    Ok(CryoImport {
        batch,
        files: files.len(),
    })
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), CryoError> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| CryoError::Io(format!("{}: {e}", dir.display())))?;
    for entry in entries {
        let path = entry.map_err(|e| CryoError::Io(e.to_string()))?.path();
        if path.is_dir() {
            collect(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "parquet") {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow::array::{ArrayRef, BinaryBuilder, StringBuilder, UInt32Builder, UInt64Builder};
    use arrow::datatypes::{DataType, Field, Schema};
    use std::sync::Arc;

    fn write(dir: &Path, name: &str, cols: Vec<(&str, ArrayRef)>) {
        let schema = Arc::new(Schema::new(
            cols.iter()
                .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
                .collect::<Vec<_>>(),
        ));
        let batch =
            RecordBatch::try_new(schema.clone(), cols.into_iter().map(|(_, a)| a).collect())
                .unwrap();
        let file = std::fs::File::create(dir.join(name)).unwrap();
        let mut w = parquet::arrow::ArrowWriter::try_new(file, schema, None).unwrap();
        w.write(&batch).unwrap();
        w.close().unwrap();
    }

    fn bin(vals: &[&[u8]]) -> ArrayRef {
        let mut b = BinaryBuilder::new();
        for v in vals {
            b.append_value(v);
        }
        Arc::new(b.finish())
    }
    fn u64s(vals: &[u64]) -> ArrayRef {
        let mut b = UInt64Builder::new();
        for v in vals {
            b.append_value(*v);
        }
        Arc::new(b.finish())
    }
    fn u32s(vals: &[u32]) -> ArrayRef {
        let mut b = UInt32Builder::new();
        for v in vals {
            b.append_value(*v);
        }
        Arc::new(b.finish())
    }
    fn strs(vals: &[&str]) -> ArrayRef {
        let mut b = StringBuilder::new();
        for v in vals {
            b.append_value(v);
        }
        Arc::new(b.finish())
    }

    #[test]
    fn imports_a_cryo_directory() {
        let dir = tempfile::tempdir().unwrap();
        let h1 = [1u8; 32];
        let h2 = [2u8; 32];
        let h0 = [0u8; 32];
        let author = [9u8; 20];
        write(
            dir.path(),
            "ethereum__blocks__00000010_to_00000011.parquet",
            vec![
                ("block_hash", bin(&[&h1, &h2])),
                ("parent_hash", bin(&[&h0, &h1])),
                ("author", bin(&[&author, &author])),
                ("block_number", u32s(&[10, 11])),
                ("gas_used", u64s(&[21_000, 0])),
                ("gas_limit", u64s(&[30_000_000, 30_000_000])),
                ("timestamp", u32s(&[100, 112])),
            ],
        );
        let tx = [0xaau8; 32];
        let sender = [0xeeu8; 20];
        write(
            dir.path(),
            "ethereum__transactions__00000010_to_00000011.parquet",
            vec![
                ("block_number", u32s(&[10])),
                ("transaction_index", u64s(&[0])),
                ("transaction_hash", bin(&[&tx])),
                ("nonce", u64s(&[0])),
                ("from_address", bin(&[&sender])),
                ("value_string", strs(&["1000000000000000000000000"])),
                ("input", bin(&[&[0x60, 0x00]])),
                ("gas_limit", u64s(&[100_000])),
                ("transaction_type", u32s(&[2])),
            ],
        );
        let created = [0xc1u8; 20];
        write(
            dir.path(),
            "ethereum__traces__00000010_to_00000011.parquet",
            vec![
                ("action_type", strs(&["create"])),
                ("action_from", bin(&[&sender])),
                ("action_value", strs(&["0"])),
                ("action_init", bin(&[&[0x60, 0x00]])),
                ("result_address", bin(&[&created])),
                ("result_code", bin(&[&[0x00]])),
                ("trace_address", strs(&[""])),
                ("subtraces", u64s(&[0])),
                ("transaction_index", u64s(&[0])),
                ("transaction_hash", bin(&[&tx])),
                ("block_number", u32s(&[10])),
                ("block_hash", bin(&[&h1])),
            ],
        );

        let import = read_dir(dir.path()).unwrap();
        let b = &import.batch;
        assert_eq!(import.files, 3);
        assert_eq!(b.range, Some(BlockRange::new(10, 12)));
        paralens_facts::validate(b).unwrap();
        assert_eq!(b.blocks[0].tx_count, 1);
        assert_eq!(
            b.transactions[0].block_hash,
            B256::from(h1),
            "filled from blocks"
        );
        assert_eq!(
            b.transactions[0].value,
            "1000000000000000000000000".parse::<U256>().unwrap()
        );
        assert_eq!(
            b.transactions[0].contract_address,
            Some(Address::from(created))
        );
        assert_eq!(b.contracts.len(), 1);
        assert_eq!(
            b.contracts[0].code_hash,
            alloy_primitives::keccak256([0x00])
        );
        assert!(b.coverage.traces);
    }

    #[test]
    fn refuses_lossy_values() {
        let dir = tempfile::tempdir().unwrap();
        let h1 = [1u8; 32];
        write(
            dir.path(),
            "b.parquet",
            vec![
                ("block_hash", bin(&[&h1])),
                ("parent_hash", bin(&[&[0u8; 32]])),
                ("author", bin(&[&[9u8; 20]])),
                ("block_number", u32s(&[1])),
                ("gas_used", u64s(&[0])),
                ("gas_limit", u64s(&[0])),
                ("timestamp", u32s(&[1])),
            ],
        );
        let mut f = arrow::array::Float64Builder::new();
        f.append_value(1.0);
        write(
            dir.path(),
            "t.parquet",
            vec![
                ("block_number", u32s(&[1])),
                ("transaction_index", u64s(&[0])),
                ("transaction_hash", bin(&[&[0xaa; 32]])),
                ("nonce", u64s(&[0])),
                ("from_address", bin(&[&[0xee; 20]])),
                ("value_f64", Arc::new(f.finish()) as ArrayRef),
                ("gas_limit", u64s(&[0])),
            ],
        );
        let err = read_dir(dir.path()).unwrap_err().to_string();
        assert!(err.contains("lossy"), "{err}");
        let _ = DataType::Null;
    }

    #[test]
    fn trace_addresses_parse() {
        assert_eq!(parse_trace_address("").unwrap(), Vec::<u32>::new());
        assert_eq!(parse_trace_address("0_3_1").unwrap(), vec![0, 3, 1]);
        assert!(parse_trace_address("a").is_err());
    }
}
