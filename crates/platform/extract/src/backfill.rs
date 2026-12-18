//! Backfill whole, finalized partitions.

use std::time::Duration;

use futures::{StreamExt, TryStreamExt};
use paralens_facts::{BlockRange, FactError, FactStore, Table};
use paralens_telemetry::Registry;

use crate::source::{with_retry, Source, SourceError};

#[derive(Debug, thiserror::Error)]
pub enum BackfillError {
    #[error("source error in {range}: {source}")]
    Source {
        range: BlockRange,
        #[source]
        source: SourceError,
    },
    #[error("store error in {range}: {source}")]
    Store {
        range: BlockRange,
        #[source]
        source: FactError,
    },
    #[error(transparent)]
    Heads(SourceError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackfillReport {
    /// Partitions written by this run.
    pub written: Vec<BlockRange>,
    /// Partitions already complete, left alone.
    pub skipped: Vec<BlockRange>,
    /// Set when the requested end was past the finalized head and was cut back.
    pub clamped_to: Option<u64>,
}

/// Is every table this source fills already committed for `range`, with at
/// least the source's trace coverage?
fn complete(store: &FactStore, source: &dyn Source, range: BlockRange) -> Result<bool, FactError> {
    for table in source.tables() {
        let Some(m) = store.dataset().manifest(table.name(), range)? else {
            return Ok(false);
        };
        let coverage_matters = matches!(table, Table::Traces | Table::Contracts);
        if coverage_matters && source.coverage().traces && !m.coverage.traces {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Write every whole partition in `range` at or below the source's finalized
/// head. Partitions already complete are skipped, so a backfill can be rerun
/// after a failure and resumes where it stopped.
///
/// # Errors
/// Returns the first partition that fails after retries; partitions written
/// before it stay written.
pub async fn backfill(
    source: &dyn Source,
    store: &FactStore,
    range: BlockRange,
    concurrency: usize,
    metrics: Option<&Registry>,
) -> Result<BackfillReport, BackfillError> {
    let heads = source.heads().await.map_err(BackfillError::Heads)?;
    let end = range.end.min(heads.finalized + 1);
    let mut report = BackfillReport {
        clamped_to: (end < range.end).then_some(end),
        ..BackfillReport::default()
    };
    let parts = store
        .layout()
        .whole_partitions(BlockRange::new(range.start, end.max(range.start)));
    let mut todo = Vec::new();
    for p in parts {
        if complete(store, source, p).map_err(|e| BackfillError::Store {
            range: p,
            source: e,
        })? {
            report.skipped.push(p);
        } else {
            todo.push(p);
        }
    }
    let chain = store.chain_id().to_string();
    let name = source.name();
    let written: Vec<BlockRange> = futures::stream::iter(todo)
        .map(|p| {
            let (chain, name) = (chain.clone(), name.clone());
            async move {
                let batch = with_retry(5, Duration::from_millis(500), || source.fetch(p))
                    .await
                    .map_err(|e| {
                        if let Some(m) = metrics {
                            m.inc(
                                "paralens_source_errors_total",
                                "Source calls that failed after retries.",
                                &[("chain", &chain), ("source", &name)],
                            );
                        }
                        BackfillError::Source {
                            range: p,
                            source: e,
                        }
                    })?;
                store
                    .write_batch(&batch, &name)
                    .map_err(|e| BackfillError::Store {
                        range: p,
                        source: e,
                    })?;
                if let Some(m) = metrics {
                    m.inc(
                        "paralens_partitions_written_total",
                        "Immutable partitions written.",
                        &[("chain", &chain)],
                    );
                }
                tracing::info!(partition = %p, source = %name, "partition written");
                Ok::<_, BackfillError>(p)
            }
        })
        .buffer_unordered(concurrency.max(1))
        .try_collect()
        .await?;
    report.written = written;
    report.written.sort();
    Ok(report)
}
