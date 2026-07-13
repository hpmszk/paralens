//! Hermetic offline [`ChainProvider`] backed by committed JSON fixtures.
//!
//! This is the engine seam that makes the transaction corpus deterministic and
//! CI-friendly: it serves a `RawTransaction` (`tx.json`) and a
//! `NormalizedCallFrame` (`trace.json`) straight off disk, so L0 reconstruction
//! and every downstream layer (L1-L6) run with **zero RPC and zero env vars**.
//!
//! Fixtures are minted by `paralens --dump-fixture <dir> <tx_hash>` (which sources
//! the bytes from the live RPC or the `.paralens_data` cache) and then committed
//! under `tests/corpus/<category>/<id>/`. See `tests/corpus/main.rs` for the
//! data-driven runner and `CLAUDE.md` for the add-a-fixture workflow.

use std::path::{Path, PathBuf};

use alloy_primitives::B256;
use async_trait::async_trait;

use crate::reconstruction::boundary::RawTransaction;
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::ingestion::{ChainId, ChainProvider};
use crate::reconstruction::trace_rpc::{NormalizedCallFrame, ProviderId};

/// Filename of the committed `RawTransaction` within a fixture directory.
pub const TX_FILE: &str = "tx.json";
/// Filename of the committed `NormalizedCallFrame` within a fixture directory.
pub const TRACE_FILE: &str = "trace.json";

/// Reads a single committed transaction fixture from a directory.
///
/// One provider serves one fixture directory; the corpus runner builds one per
/// `tests/corpus/<category>/<id>/`. The requested `tx_hash` is validated against
/// the committed `tx.json` so a mislabeled fixture fails loudly rather than
/// silently classifying the wrong transaction.
pub struct FixtureProvider {
    dir: PathBuf,
    chain_id: ChainId,
}

impl FixtureProvider {
    /// Point at a fixture directory containing `tx.json` and `trace.json`.
    pub fn new(dir: impl Into<PathBuf>, chain_id: ChainId) -> Self {
        Self {
            dir: dir.into(),
            chain_id,
        }
    }

    fn read_json<T: serde::de::DeserializeOwned>(
        &self,
        file: &str,
    ) -> Result<T, ReconstructionError> {
        let path: &Path = &self.dir.join(file);
        let bytes = std::fs::read(path).map_err(|e| {
            ReconstructionError::Provider(format!("fixture read {}: {e}", path.display()))
        })?;
        serde_json::from_slice(&bytes).map_err(|e| {
            ReconstructionError::Provider(format!("fixture parse {}: {e}", path.display()))
        })
    }
}

#[async_trait]
impl ChainProvider for FixtureProvider {
    fn chain_id(&self) -> ChainId {
        self.chain_id
    }

    fn provider_id(&self) -> ProviderId {
        ProviderId::Custom("fixture".to_string())
    }

    async fn fetch_transaction(
        &self,
        tx_hash: B256,
    ) -> Result<RawTransaction, ReconstructionError> {
        let tx: RawTransaction = self.read_json(TX_FILE)?;
        if tx.hash != tx_hash {
            return Err(ReconstructionError::Provider(format!(
                "fixture {} holds tx {:#x} but {:#x} was requested",
                self.dir.display(),
                tx.hash,
                tx_hash
            )));
        }
        Ok(tx)
    }

    async fn fetch_trace(
        &self,
        _tx_hash: B256,
    ) -> Result<NormalizedCallFrame, ReconstructionError> {
        self.read_json(TRACE_FILE)
    }
}
