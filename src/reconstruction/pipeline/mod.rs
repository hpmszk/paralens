//! End-to-end truth-path orchestration.

use std::sync::Arc;

use crate::reconstruction::attribution::{
    attribute_from_call_tree_with_context, reconcile_attributed_logs_to_receipt, validate_attribution,
    DataQuality,
};
use crate::reconstruction::cache::TraceCache;
use crate::reconstruction::route::{classify_truth_requirement, TruthRequirement};
use crate::reconstruction::{reconstruct_movements_attributed, reconstruct_movements, Movement, RawTransaction};
use crate::reconstruction::trace_rpc::TraceRpc;

pub mod config;
pub mod error;

pub use config::PipelineConfig;
pub use error::PipelineError;

pub struct PipelineRunner {
    trace: Arc<dyn TraceRpc>,
    cache: Arc<dyn TraceCache>,
    schema_version: u32,
}

impl PipelineRunner {
    pub fn new(
        trace: Arc<dyn TraceRpc>,
        cache: Arc<dyn TraceCache>,
        schema_version: u32,
    ) -> Self {
        Self {
            trace,
            cache,
            schema_version,
        }
    }

    pub async fn run(
        &self,
        raw: &RawTransaction,
        force_truth: bool,
    ) -> Result<(Vec<Movement>, DataQuality), PipelineError> {
        if !force_truth && classify_truth_requirement(raw) == TruthRequirement::Heuristic {
            return Ok((reconstruct_movements(raw), DataQuality::Degraded));
        }

        let movement_key = (raw.hash, self.schema_version);
        if let Some(movements) = self.cache.get_movements(movement_key).await {
            let quality = self
                .cache
                .data_quality(raw.hash)
                .await
                .unwrap_or(DataQuality::Canonical);
            return Ok(((*movements).clone(), quality));
        }

        let attribution = if let Some(attribution) = self.cache.get_attribution(raw.hash).await {
            attribution
        } else {
            let root = match self.trace.trace_transaction(raw.hash).await {
                Ok(root) => root,
                Err(err) => {
                    self.cache.mark_unavailable(raw.hash).await;
                    return Err(PipelineError::Trace(err));
                }
            };
            let mut attribution = attribute_from_call_tree_with_context(
                raw.hash,
                self.trace.provider_id(),
                &root,
            );
            if let Err(e) = reconcile_attributed_logs_to_receipt(&mut attribution, &raw.logs) {
                return Err(PipelineError::Attribution(e));
            }
            if let Err(err) = validate_attribution(&raw.logs, &attribution) {
                // TODO(architecture §3.3.5): issue structLogs validation RPC and compare opcode counts.
                attribution.data_quality = DataQuality::ValidationRequired;
                self.cache.put_attribution(raw.hash, attribution).await;
                return Err(PipelineError::Validation(err));
            }
            self.cache.put_attribution(raw.hash, attribution).await;
            self.cache
                .get_attribution(raw.hash)
                .await
                .ok_or(PipelineError::Unavailable)?
        };

        let movements = reconstruct_movements_attributed(raw, &attribution);
        self.cache
            .put_movements(movement_key, movements.clone())
            .await;
        Ok((movements, attribution.data_quality))
    }
}
