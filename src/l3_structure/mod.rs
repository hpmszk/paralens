#![forbid(unsafe_code)]

pub mod attribution;
pub mod economics;
mod lib;
pub mod primitives;
pub mod scope_tree;

pub use attribution::{attribution_context_from_evidence, AttributionContext, AuthorityStatus};
pub use economics::{
    economic_sheet_for_route, has_multi_venue_price_convergence, EconomicLeg, EconomicSheet,
};
pub use lib::{build_l3_structure, L3StructuralQuality, L3Structure, L3UnsupportedReason};
pub use primitives::{
    RefusalReason, ResidualReason, StructuralInvariant, StructuralPrimitive, StructuralPrimitiveId,
    StructuralPrimitiveKind,
};
pub use scope_tree::{
    build_closed_value_system_scopes, build_initial_scope_tree, build_scope_tree, FlowScope,
    ScopeId, ScopeKind, ScopeStatus, ScopeTree,
};
