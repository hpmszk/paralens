//! How Layer-1 movements were built (Hypersync-only vs Geth `debug_traceTransaction` path).

use std::fmt;

use crate::attribution::DataQuality;

/// Whether L1 is from Hypersync heuristics only or from the truth-path pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum L1ReconstructionProvenance {
    /// No trace RPC in env, or the synchronous engine path: logs + Parity-style traces from Hypersync.
    HypersyncHeuristic,
    /// Classifier required heuristic L1: pipeline used `reconstruct_movements` only (no Geth `debug_traceTransaction` call).
    PipelineHeuristic {
        quality: DataQuality,
    },
    /// Geth `callTracer` (+ withLog) + call-tree / log alignment.
    Attributed {
        quality: DataQuality,
    },
    /// Trace was configured but the pipeline errored: output matches [`reconstruct_movements`].
    FallbackHeuristic {
        reason: String,
    },
}

impl fmt::Display for L1ReconstructionProvenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            L1ReconstructionProvenance::HypersyncHeuristic => {
                write!(
                    f,
                    "L1: Hypersync logs+traces + heuristic (no trace RPC; no debug_traceTransaction)"
                )
            }
            L1ReconstructionProvenance::PipelineHeuristic { quality } => {
                write!(
                    f,
                    "L1: classifier=heuristic; pipeline used Hypersync-only reconstruction (data_quality={quality:?})"
                )
            }
            L1ReconstructionProvenance::Attributed { quality } => {
                write!(
                    f,
                    "L1: Geth debug_traceTransaction (callTracer+withLog) + attributed timeline (data_quality={quality:?})"
                )
            }
            L1ReconstructionProvenance::FallbackHeuristic { reason } => {
                write!(
                    f,
                    "L1: **FALLBACK** — same as `reconstruct_movements` from Hypersync; trace/attribution failed: {reason}"
                )
            }
        }
    }
}
