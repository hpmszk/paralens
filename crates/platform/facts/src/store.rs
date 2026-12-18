//! Partitioned datasets, manifests, and the provisional tip.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use alloy_primitives::B256;
use serde::{Deserialize, Serialize};

use crate::columnar::{from_parquet, rows_content_id, to_parquet, Row};
use crate::model::{Block, Contract, FactBatch, Log, Table, Trace, Transaction};
use crate::{validate, BlockRange, Coverage, FactError, SCHEMA_VERSION};

/// Tables whose contents depend on trace coverage. A partition of one of these
/// written without traces may be replaced by one written with traces.
const COVERAGE_DEPENDENT: [&str; 2] = ["traces", "contracts"];

/// Default partition width in blocks (cryo's default chunk size).
pub const DEFAULT_PARTITION_WIDTH: u64 = 1_000;

/// Partition width, fixed when a dataset is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub chain_id: u64,
    pub partition_width: u64,
}

impl Layout {
    /// The partition holding `block`.
    #[must_use]
    pub fn partition_of(&self, block: u64) -> BlockRange {
        let start = block - block % self.partition_width;
        BlockRange::new(start, start + self.partition_width)
    }

    /// Whole partitions inside `range` (partial partitions at either edge are left out).
    #[must_use]
    pub fn whole_partitions(&self, range: BlockRange) -> Vec<BlockRange> {
        let w = self.partition_width;
        let mut start = range.start.div_ceil(w) * w;
        let mut out = Vec::new();
        while start + w <= range.end {
            out.push(BlockRange::new(start, start + w));
            start += w;
        }
        out
    }

    #[must_use]
    pub fn is_partition(&self, range: BlockRange) -> bool {
        range.start.is_multiple_of(self.partition_width) && range.len() == self.partition_width
    }
}

/// Written next to every partition file; its presence marks the partition committed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub table: String,
    pub chain_id: u64,
    pub start: u64,
    pub end: u64,
    pub rows: u64,
    pub content_id: String,
    pub schema_version: u32,
    pub source: String,
    pub coverage: Coverage,
    /// Parent hash of the first block (blocks table only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_parent_hash: Option<B256>,
    /// Hash of the last block (blocks table only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_block_hash: Option<B256>,
    /// Free-form lineage, for example input content ids of a derived partition.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    pub written_at_unix: u64,
}

impl Manifest {
    #[must_use]
    pub fn range(&self) -> BlockRange {
        BlockRange::new(self.start, self.end)
    }
}

/// What to record alongside a partition write.
#[derive(Debug, Clone, Default)]
pub struct WriteMeta {
    pub chain_id: u64,
    pub source: String,
    pub coverage: Coverage,
    pub first_parent_hash: Option<B256>,
    pub last_block_hash: Option<B256>,
    pub inputs: BTreeMap<String, String>,
}

/// A manifest's inputs without the bookkeeping `supersedes` entry.
#[must_use]
pub fn own_inputs(inputs: &BTreeMap<String, String>) -> BTreeMap<&str, &str> {
    inputs
        .iter()
        .filter(|(k, _)| k.as_str() != "supersedes")
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

/// Did a write create the partition, or find identical rows already there?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Written(Manifest),
    AlreadyPresent(Manifest),
}

impl WriteOutcome {
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        match self {
            WriteOutcome::Written(m) | WriteOutcome::AlreadyPresent(m) => m,
        }
    }
}

/// A directory of tables, each split into block-range partitions.
#[derive(Debug, Clone)]
pub struct Dataset {
    dir: PathBuf,
}

fn partition_stem(range: BlockRange) -> String {
    format!("{:012}_{:012}", range.start, range.end)
}

fn parse_stem(stem: &str) -> Option<BlockRange> {
    let (a, b) = stem.split_once('_')?;
    let (start, end) = (a.parse().ok()?, b.parse().ok()?);
    (end > start).then(|| BlockRange::new(start, end))
}

/// Write `bytes` to `path` atomically: temp file in the same directory, then rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FactError> {
    let dir = path.parent().expect("partition paths have a parent");
    fs::create_dir_all(dir).map_err(|e| FactError::io(dir, e))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = path.with_extension(format!("tmp-{}-{nanos}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| FactError::io(&tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| FactError::io(path, e))
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Dataset {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    #[must_use]
    pub fn parquet_path(&self, table: &str, range: BlockRange) -> PathBuf {
        self.dir
            .join(table)
            .join(format!("{}.parquet", partition_stem(range)))
    }

    fn manifest_path(&self, table: &str, range: BlockRange) -> PathBuf {
        self.dir
            .join(table)
            .join(format!("{}.manifest.json", partition_stem(range)))
    }

    /// The manifest of a committed partition.
    ///
    /// # Errors
    /// Returns an error when the manifest exists but cannot be read.
    pub fn manifest(&self, table: &str, range: BlockRange) -> Result<Option<Manifest>, FactError> {
        let path = self.manifest_path(table, range);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| FactError::Json(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(FactError::io(&path, e)),
        }
    }

    /// Committed partitions of a table, in block order.
    ///
    /// # Errors
    /// Returns an error when the directory cannot be listed.
    pub fn list(&self, table: &str) -> Result<Vec<BlockRange>, FactError> {
        let dir = self.dir.join(table);
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(FactError::io(&dir, e)),
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| FactError::io(&dir, e))?;
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(stem) = name.strip_suffix(".manifest.json") {
                if let Some(r) = parse_stem(stem) {
                    out.push(r);
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Write one partition of rows. Rows are written exactly as given (sort first).
    ///
    /// If the partition is already committed with the same content id this is
    /// a no-op; with a different content id it is an error, never an overwrite,
    /// with two exceptions:
    ///
    /// - a coverage upgrade of `traces`/`contracts` (written without traces,
    ///   completed by a source that has them);
    /// - a derived partition (one whose `meta.inputs` names the content ids it
    ///   was built from) whose inputs have changed since it was written. It is
    ///   stale, not contradicted. With the same inputs, different rows are
    ///   still a conflict: that is non-determinism.
    ///
    /// Both record the replaced content id as `inputs.supersedes`.
    ///
    /// # Errors
    /// Returns [`FactError::ImmutableConflict`] on different rows, or an I/O or encoding error.
    pub fn write<R: Row>(
        &self,
        range: BlockRange,
        rows: &[R],
        meta: &WriteMeta,
    ) -> Result<WriteOutcome, FactError> {
        if let Some(bad) = rows.iter().find(|r| !range.contains(r.block_number())) {
            return Err(FactError::Layout(format!(
                "{} row at block {} written to partition {range}",
                R::TABLE,
                bad.block_number()
            )));
        }
        let content_id = rows_content_id(rows);
        let mut inputs = meta.inputs.clone();
        if let Some(existing) = self.manifest(R::TABLE, range)? {
            if existing.content_id == content_id {
                return Ok(WriteOutcome::AlreadyPresent(existing));
            }
            // The one permitted replacement: facts written without trace
            // coverage, completed by a source that has it.
            let upgrade = COVERAGE_DEPENDENT.contains(&R::TABLE)
                && !existing.coverage.traces
                && meta.coverage.traces;
            let stale =
                !meta.inputs.is_empty() && own_inputs(&existing.inputs) != own_inputs(&meta.inputs);
            if !upgrade && !stale {
                return Err(FactError::ImmutableConflict {
                    table: R::TABLE.into(),
                    range,
                    stored: existing.content_id,
                    new: content_id,
                });
            }
            inputs.insert("supersedes".into(), existing.content_id);
        }
        let manifest = Manifest {
            table: R::TABLE.into(),
            chain_id: meta.chain_id,
            start: range.start,
            end: range.end,
            rows: rows.len() as u64,
            content_id,
            schema_version: SCHEMA_VERSION,
            source: meta.source.clone(),
            coverage: meta.coverage,
            first_parent_hash: meta.first_parent_hash,
            last_block_hash: meta.last_block_hash,
            inputs,
            written_at_unix: now_unix(),
        };
        write_atomic(&self.parquet_path(R::TABLE, range), &to_parquet(rows)?)?;
        let json =
            serde_json::to_vec_pretty(&manifest).map_err(|e| FactError::Json(e.to_string()))?;
        write_atomic(&self.manifest_path(R::TABLE, range), &json)?;
        Ok(WriteOutcome::Written(manifest))
    }

    /// Read one committed partition.
    ///
    /// # Errors
    /// Returns an error when the partition is not committed or cannot be decoded.
    pub fn read<R: Row>(&self, range: BlockRange) -> Result<Vec<R>, FactError> {
        if self.manifest(R::TABLE, range)?.is_none() {
            return Err(FactError::Layout(format!(
                "{} partition {range} is not committed",
                R::TABLE
            )));
        }
        let path = self.parquet_path(R::TABLE, range);
        let bytes = fs::read(&path).map_err(|e| FactError::io(&path, e))?;
        from_parquet(bytes)
    }
}

/// The raw fact store of one chain, plus its provisional tip.
#[derive(Debug, Clone)]
pub struct FactStore {
    facts: Dataset,
    tip: PathBuf,
    layout: Layout,
}

impl FactStore {
    /// Open (or create) the store for `chain_id` under `root`.
    ///
    /// The partition width is fixed the first time; passing a different width
    /// later is an error, so partitions never overlap.
    ///
    /// # Errors
    /// Returns an error on a width or chain mismatch, or on I/O failure.
    pub fn open(root: &Path, chain_id: u64, width: Option<u64>) -> Result<Self, FactError> {
        let dir = root.join("facts").join(chain_id.to_string());
        let layout_path = dir.join("layout.json");
        let layout = match fs::read(&layout_path) {
            Ok(bytes) => {
                let stored: Layout = serde_json::from_slice(&bytes)
                    .map_err(|e| FactError::Json(format!("{}: {e}", layout_path.display())))?;
                if stored.chain_id != chain_id {
                    return Err(FactError::Layout(format!(
                        "{} is for chain {}, not {chain_id}",
                        layout_path.display(),
                        stored.chain_id
                    )));
                }
                if let Some(w) = width {
                    if w != stored.partition_width {
                        return Err(FactError::Layout(format!(
                            "store uses partitions of {} blocks, not {w}",
                            stored.partition_width
                        )));
                    }
                }
                stored
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let w = width.unwrap_or(DEFAULT_PARTITION_WIDTH);
                if w == 0 {
                    return Err(FactError::Layout("partition width must be positive".into()));
                }
                let layout = Layout {
                    chain_id,
                    partition_width: w,
                };
                let json = serde_json::to_vec_pretty(&layout)
                    .map_err(|e| FactError::Json(e.to_string()))?;
                write_atomic(&layout_path, &json)?;
                layout
            }
            Err(e) => return Err(FactError::io(&layout_path, e)),
        };
        Ok(Self {
            facts: Dataset::new(dir),
            tip: root.join("tip").join(chain_id.to_string()),
            layout,
        })
    }

    #[must_use]
    pub fn layout(&self) -> Layout {
        self.layout
    }

    #[must_use]
    pub fn chain_id(&self) -> u64 {
        self.layout.chain_id
    }

    #[must_use]
    pub fn dataset(&self) -> &Dataset {
        &self.facts
    }

    /// Is `table` committed for this partition?
    ///
    /// # Errors
    /// Returns an error when the manifest cannot be read.
    pub fn has(&self, table: Table, range: BlockRange) -> Result<bool, FactError> {
        Ok(self.facts.manifest(table.name(), range)?.is_some())
    }

    /// Validate and write every table a batch fills. The batch must cover exactly one partition.
    ///
    /// # Errors
    /// Returns a validation, layout, immutability or I/O error; nothing is
    /// written when validation fails.
    pub fn write_batch(
        &self,
        batch: &FactBatch,
        source: &str,
    ) -> Result<Vec<WriteOutcome>, FactError> {
        let range = batch
            .range
            .ok_or_else(|| FactError::Layout("batch has no range".into()))?;
        if !self.layout.is_partition(range) {
            return Err(FactError::Layout(format!(
                "{range} is not a partition of width {}",
                self.layout.partition_width
            )));
        }
        let mut batch = batch.clone();
        batch.normalize();
        validate(&batch)?;
        let mut meta = WriteMeta {
            chain_id: self.chain_id(),
            source: source.into(),
            coverage: batch.coverage,
            ..WriteMeta::default()
        };
        let mut out = Vec::new();
        // Blocks last: its manifest carries the hash chain, and readers treat
        // a committed blocks partition as "this range is done".
        for table in [
            Table::Transactions,
            Table::Logs,
            Table::Traces,
            Table::Contracts,
            Table::Blocks,
        ] {
            if !batch.tables.contains(&table) {
                continue;
            }
            let ds = &self.facts;
            let outcome = match table {
                Table::Transactions => ds.write(range, &batch.transactions, &meta)?,
                Table::Logs => ds.write(range, &batch.logs, &meta)?,
                Table::Traces => ds.write(range, &batch.traces, &meta)?,
                Table::Contracts => ds.write(range, &batch.contracts, &meta)?,
                Table::Blocks => {
                    meta.first_parent_hash = batch.blocks.first().map(|b| b.parent_hash);
                    meta.last_block_hash = batch.blocks.last().map(|b| b.block_hash);
                    ds.write(range, &batch.blocks, &meta)?
                }
            };
            out.push(outcome);
        }
        Ok(out)
    }

    /// Read the committed tables of a partition into one batch.
    ///
    /// # Errors
    /// Returns an error when a requested table is not committed.
    pub fn read_batch(&self, range: BlockRange, tables: &[Table]) -> Result<FactBatch, FactError> {
        let mut coverage = Coverage { traces: true };
        let mut batch = FactBatch::new(range, tables, Coverage::default());
        for table in tables {
            let m = self.facts.manifest(table.name(), range)?.ok_or_else(|| {
                FactError::Layout(format!("{} {range} is not committed", table.name()))
            })?;
            coverage.traces &= m.coverage.traces;
            match table {
                Table::Blocks => batch.blocks = self.facts.read::<Block>(range)?,
                Table::Transactions => {
                    batch.transactions = self.facts.read::<Transaction>(range)?
                }
                Table::Logs => batch.logs = self.facts.read::<Log>(range)?,
                Table::Traces => batch.traces = self.facts.read::<Trace>(range)?,
                Table::Contracts => batch.contracts = self.facts.read::<Contract>(range)?,
            }
        }
        batch.coverage = coverage;
        Ok(batch)
    }

    /// Committed partitions of a table.
    ///
    /// # Errors
    /// Returns an error when the directory cannot be listed.
    pub fn partitions(&self, table: Table) -> Result<Vec<BlockRange>, FactError> {
        self.facts.list(table.name())
    }

    /// Breaks in the hash chain between adjacent committed `blocks` partitions.
    ///
    /// # Errors
    /// Returns an error when manifests cannot be read.
    pub fn chain_breaks(&self) -> Result<Vec<(BlockRange, BlockRange)>, FactError> {
        let parts = self.partitions(Table::Blocks)?;
        let mut breaks = Vec::new();
        for pair in parts.windows(2) {
            if pair[0].end != pair[1].start {
                continue; // a gap, not a break
            }
            let a = self.facts.manifest("blocks", pair[0])?;
            let b = self.facts.manifest("blocks", pair[1])?;
            if let (Some(a), Some(b)) = (a, b) {
                if a.last_block_hash != b.first_parent_hash {
                    breaks.push((pair[0], pair[1]));
                }
            }
        }
        Ok(breaks)
    }

    /// Hash of a block held in a committed partition, if any.
    ///
    /// # Errors
    /// Returns an error when the partition cannot be read.
    pub fn committed_hash(&self, block: u64) -> Result<Option<B256>, FactError> {
        let part = self.layout.partition_of(block);
        let Some(m) = self.facts.manifest("blocks", part)? else {
            return Ok(None);
        };
        if block == part.last() {
            return Ok(m.last_block_hash);
        }
        Ok(self
            .facts
            .read::<Block>(part)?
            .into_iter()
            .find(|b| b.block_number == block)
            .map(|b| b.block_hash))
    }

    // ---- provisional tip ---------------------------------------------------

    fn tip_path(&self, number: u64, hash: B256) -> PathBuf {
        self.tip.join(format!("{number:012}_{hash}.json"))
    }

    /// Store one provisional block (a batch covering exactly that block).
    ///
    /// # Errors
    /// Returns an error when the batch is not one valid block, or on I/O failure.
    pub fn put_provisional(&self, batch: &FactBatch) -> Result<(), FactError> {
        let mut batch = batch.clone();
        batch.normalize();
        validate(&batch)?;
        let [block] = batch.blocks.as_slice() else {
            return Err(FactError::Layout(
                "a provisional batch holds exactly one block".into(),
            ));
        };
        let json = serde_json::to_vec(&batch).map_err(|e| FactError::Json(e.to_string()))?;
        write_atomic(&self.tip_path(block.block_number, block.block_hash), &json)
    }

    /// Provisional blocks held, by number.
    ///
    /// # Errors
    /// Returns an error when the tip directory cannot be listed.
    pub fn provisional(&self) -> Result<BTreeMap<u64, B256>, FactError> {
        let entries = match fs::read_dir(&self.tip) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(e) => return Err(FactError::io(&self.tip, e)),
        };
        let mut out = BTreeMap::new();
        for entry in entries {
            let entry = entry.map_err(|e| FactError::io(&self.tip, e))?;
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(stem) = name.strip_suffix(".json") else {
                continue;
            };
            let Some((n, h)) = stem.split_once('_') else {
                continue;
            };
            if let (Ok(n), Ok(h)) = (n.parse::<u64>(), h.parse::<B256>()) {
                out.insert(n, h);
            }
        }
        Ok(out)
    }

    /// Read a provisional block.
    ///
    /// # Errors
    /// Returns an error when it is missing or unreadable.
    pub fn get_provisional(&self, number: u64, hash: B256) -> Result<FactBatch, FactError> {
        let path = self.tip_path(number, hash);
        let bytes = fs::read(&path).map_err(|e| FactError::io(&path, e))?;
        serde_json::from_slice(&bytes).map_err(|e| FactError::Json(e.to_string()))
    }

    /// Drop a provisional block.
    ///
    /// # Errors
    /// Returns an error on I/O failure other than "already gone".
    pub fn remove_provisional(&self, number: u64, hash: B256) -> Result<(), FactError> {
        let path = self.tip_path(number, hash);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(FactError::io(&path, e)),
        }
    }
}
