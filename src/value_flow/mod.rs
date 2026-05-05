//! L3 Transaction Value Flow Graph (TVFG) — authoritative value-flow backbone for motifs.
#![forbid(unsafe_code)]

pub use crate::l2_ledger::build_tvfg;
pub use crate::l2_ledger::tvfg::{
    AssetKind, Edge, EdgeProvenance, FlowStats, LaneId, Node, TVFG as TransactionValueFlow,
};
pub use crate::l2_ledger::LedgerBuildError as TvfgBuildError;
pub use crate::l3_structure::{
    attribution_context_from_evidence, build_l3_structure, AttributionContext, AuthorityStatus,
    FlowScope, L3StructuralQuality, L3Structure, RefusalReason, ScopeId, ScopeKind, ScopeStatus,
    ScopeTree, StructuralPrimitive, StructuralPrimitiveId, StructuralPrimitiveKind,
};
