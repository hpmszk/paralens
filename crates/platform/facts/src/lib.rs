//! The immutable fact store (ADR 0001, `docs/architecture/data-model.md`).
//!
//! Raw chain data lives here as Parquet partitions keyed by block range.
//! A partition is written once, only when every block in it is finalized, and
//! is never rewritten: a second write with different rows is an error.
//!
//! - [`model`]: the row types (blocks, transactions, logs, traces, contracts).
//! - [`columnar`]: one column definition per field, from which the Arrow
//!   schema, the Parquet codec, the content id and the ClickHouse DDL all derive.
//! - [`store`]: partitioned datasets, manifests and the provisional tip.
//! - [`validate`](mod@validate): the checks a batch must pass before it is written.

pub mod columnar;
pub mod model;
pub mod store;
pub mod validate;

pub use columnar::{Column, Kind, Row, RowReader, Value};
pub use model::{Block, CallType, Contract, FactBatch, Log, Table, Trace, TraceKind, Transaction};
pub use store::{Dataset, FactStore, Layout, Manifest};
pub use validate::{validate, ValidationError};

use serde::{Deserialize, Serialize};

/// Bumped whenever a raw fact table's columns change. Recorded in every manifest.
pub const SCHEMA_VERSION: u32 = 1;

/// A half-open block range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BlockRange {
    pub start: u64,
    pub end: u64,
}

impl BlockRange {
    /// # Panics
    /// Panics if `end < start`.
    #[must_use]
    pub fn new(start: u64, end: u64) -> Self {
        assert!(
            end >= start,
            "block range end {end} is before start {start}"
        );
        Self { start, end }
    }

    #[must_use]
    pub fn len(&self) -> u64 {
        self.end - self.start
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }

    #[must_use]
    pub fn contains(&self, block: u64) -> bool {
        (self.start..self.end).contains(&block)
    }

    /// The last block in the range.
    ///
    /// # Panics
    /// Panics on an empty range.
    #[must_use]
    pub fn last(&self) -> u64 {
        assert!(!self.is_empty(), "empty range has no last block");
        self.end - 1
    }
}

impl std::fmt::Display for BlockRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}, {})", self.start, self.end)
    }
}

/// Which tables a source could fill completely for a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Coverage {
    /// Call traces are present, so `traces` is complete and `contracts`
    /// includes contracts created by other contracts. Without traces,
    /// `contracts` holds only top-level deployments.
    pub traces: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum FactError {
    #[error("io error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parquet: {0}")]
    Parquet(String),
    #[error("arrow: {0}")]
    Arrow(String),
    #[error("json: {0}")]
    Json(String),
    #[error("column {column}: {reason}")]
    Column { column: String, reason: String },
    #[error("partition {range} of {table} already holds different rows (stored {stored}, new {new}); finalized facts are never rewritten")]
    ImmutableConflict {
        table: String,
        range: BlockRange,
        stored: String,
        new: String,
    },
    #[error("layout mismatch: {0}")]
    Layout(String),
    #[error(transparent)]
    Invalid(#[from] ValidationError),
}

impl FactError {
    pub(crate) fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}
