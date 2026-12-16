//! Transaction reverted detector.

use crate::l3_structure::FlowScope;
use crate::l4_meaning::detector::{provenance, Detector, DetectorCtx, DetectorOutput};
use crate::l4_meaning::motif::{ClaimConfidence, DetectorId, Motif, MotifKind, MotifStatus};

/// Emits a transaction-level reverted motif when execution reverted.
pub struct TransactionRevertedDetector;

impl Detector for TransactionRevertedDetector {
    fn id(&self) -> DetectorId {
        1
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, _scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        ctx.tx_reverted && ctx.motif_id_base == 0
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        DetectorOutput {
            motifs: vec![Motif {
                id: ctx.motif_id_base,
                kind: MotifKind::TransactionReverted,
                status: MotifStatus::StructurallyClosed,
                confidence: ClaimConfidence::High,
                scope_id: scope.id,
                actor: None,
                counterparties: Vec::new(),
                input_edges: Vec::new(),
                output_edges: Vec::new(),
                fee_edges: Vec::new(),
                envelope_shared_edges: Vec::new(),
                residual_edges: Vec::new(),
                non_value_events: Vec::new(),
                structural_primitives: Vec::new(),
                registry_evidence: Vec::new(),
                evidence: scope.evidence.clone(),
                provenance: provenance(ctx, self),
                refusal_reasons: Vec::new(),
                mechanism: false,
            }],
            coverage_claims: Vec::new(),
        }
    }
}
