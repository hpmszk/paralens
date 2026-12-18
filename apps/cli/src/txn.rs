//! The transaction engine (`paralens_txn`) behind the API's `TxAnalyzer` seam.

use std::sync::Arc;

use alloy_primitives::B256;
use anyhow::{Context, Result};
use async_trait::async_trait;
use paralens_api::{TxAnalyzer, TxError};
use paralens_extract::rpc::JsonRpc;
use paralens_txn::analysis::{analyze_transaction, AnalyzeOptions};
use paralens_txn::presentation::tx_report::{tx_report, TxReport};
use paralens_txn::reconstruction::ingestion::HyperSyncProvider;
use paralens_txn::registry::{
    is_flagged, load_registry_from_slice, RegistryResolverImpl, EMBEDDED_REGISTRY_YAML,
};
use paralens_txn::{ChainId, ChainProvider, ChainnodesProvider, ReconstructionError};
use paralens_verify::Sealed;
use serde_json::Value;

/// Where traces come from.
pub enum TraceSource {
    /// A `debug_traceTransaction` endpoint (callTracer + prestateTracer).
    Geth(String),
    /// Envio HyperSync with traces; the block is found first over `rpc`.
    HyperSync {
        url: String,
        token: String,
        rpc: JsonRpc,
    },
}

impl TraceSource {
    fn name(&self) -> &'static str {
        match self {
            Self::Geth(_) => "debug_traceTransaction",
            Self::HyperSync { .. } => "hypersync",
        }
    }
}

/// One chain's analyzer: a trace source and the protocol registry.
pub struct EngineTx {
    source: TraceSource,
    chain: ChainId,
    registry: Arc<RegistryResolverImpl>,
    /// RPC used for USD valuation at the transaction's block.
    price_rpc: Option<String>,
}

/// The embedded protocol registry (Ethereum contracts).
///
/// # Errors
/// The embedded YAML does not parse (a build defect).
pub fn registry() -> Result<Arc<RegistryResolverImpl>> {
    let snapshot = load_registry_from_slice(EMBEDDED_REGISTRY_YAML.as_bytes(), "embedded registry")
        .context("embedded protocol registry")?;
    Ok(Arc::new(RegistryResolverImpl::new(snapshot)))
}

impl EngineTx {
    #[must_use]
    pub fn new(
        source: TraceSource,
        chain: u64,
        registry: Arc<RegistryResolverImpl>,
        price_rpc: Option<String>,
    ) -> Self {
        Self {
            source,
            chain: ChainId::from_u64(chain),
            registry,
            price_rpc,
        }
    }
}

/// Drop curated attribution labels from counterparties. ParaLens findings
/// never name people (ADR 0002); infrastructure labels (block builders) stay.
/// The seal is recomputed so the served report still verifies.
fn redact(report: &mut TxReport) {
    let mut changed = false;
    for step in &mut report.steps {
        for cp in &mut step.counterparties {
            if cp.label.is_some() && is_flagged(&cp.address) {
                cp.label = None;
                changed = true;
            }
        }
    }
    if changed {
        if let Ok(hash) = report.recompute_hash() {
            if let Some(seal) = report.seal.as_mut() {
                seal.output_hash = hash;
            }
        }
    }
}

/// An error message with every URL-like token removed (RPC URLs embed keys).
fn scrub(e: &anyhow::Error) -> String {
    format!("{e:#}")
        .split_whitespace()
        .map(|w| if w.contains("://") { "<url>" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

#[async_trait]
impl TxAnalyzer for EngineTx {
    async fn analyze(&self, hash: B256) -> Result<Value, TxError> {
        // A fresh provider per request: its caches must not grow for the life
        // of the server.
        match &self.source {
            TraceSource::Geth(url) => {
                let provider = ChainnodesProvider::new(url.clone(), self.chain)
                    .map_err(|e| TxError::Upstream(scrub(&e.into())))?;
                // Best effort: without it native-balance economics degrade.
                let diff = provider.fetch_prestate_diff(hash).await.unwrap_or(None);
                self.run(&provider, hash, diff).await
            }
            TraceSource::HyperSync { url, token, rpc } => {
                let tx: Option<Value> = rpc
                    .call(
                        "eth_getTransactionByHash",
                        serde_json::json!([format!("{hash:#x}")]),
                    )
                    .await
                    .map_err(|e| TxError::Upstream(scrub(&anyhow::anyhow!("{e}"))))?;
                let Some(tx) = tx else {
                    return Err(TxError::NotFound);
                };
                let block = tx
                    .get("blockNumber")
                    .and_then(Value::as_str)
                    .and_then(|b| u64::from_str_radix(b.trim_start_matches("0x"), 16).ok());
                let Some(block) = block else {
                    // Known to the node but not mined yet.
                    return Err(TxError::NotFound);
                };
                let provider = HyperSyncProvider::new(self.chain, url, token.clone())
                    .map_err(|e| TxError::Upstream(scrub(&e.into())))?
                    .with_block_hint(Some(block));
                self.run(&provider, hash, None).await
            }
        }
    }

    fn engine(&self) -> String {
        format!(
            "paralens-txn {} ({})",
            env!("CARGO_PKG_VERSION"),
            self.source.name()
        )
    }

    fn protocol_registry(&self) -> bool {
        self.chain == ChainId::Ethereum
    }

    fn extra_limitations(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.price_rpc.is_none() {
            out.push("USD valuation is not available on this chain: amounts are reported in token units only.");
        }
        if matches!(self.source, TraceSource::HyperSync { .. }) {
            out.push("No prestate balance diff on this deployment: fee-on-transfer and rebasing tokens are not cross-checked against balances.");
        }
        out
    }
}

impl EngineTx {
    async fn run<P: ChainProvider>(
        &self,
        provider: &P,
        hash: B256,
        balance_diff: Option<paralens_txn::l1_evidence::BalanceDiff>,
    ) -> Result<Value, TxError> {
        let analysis = analyze_transaction(
            provider,
            hash,
            AnalyzeOptions {
                chain_id: self.chain,
                registry: &self.registry,
                classifier_version: 1,
                price_rpc_url: self.price_rpc.as_deref(),
                price_snapshot: None,
                balance_diff,
                on_stage: None,
            },
        )
        .await
        .map_err(|e| {
            if matches!(
                e.downcast_ref::<ReconstructionError>(),
                Some(ReconstructionError::TransactionNotFound(_))
            ) {
                TxError::NotFound
            } else {
                TxError::Upstream(scrub(&e))
            }
        })?;
        let mut report = tx_report(&analysis, self.chain.as_u64(), &self.registry);
        redact(&mut report);
        serde_json::to_value(&report).map_err(|e| TxError::Upstream(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_lose_their_urls() {
        let e =
            anyhow::anyhow!("error sending request for url (https://x.example/KEY123/): timed out");
        let s = scrub(&e);
        assert!(!s.contains("KEY123"), "{s}");
        assert!(s.contains("timed out"));
    }

    #[test]
    fn the_embedded_registry_loads() {
        assert!(registry().is_ok());
    }
}
