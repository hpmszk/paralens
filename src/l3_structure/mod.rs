#![forbid(unsafe_code)]

pub mod attribution;
pub mod economics;
mod lib;
pub mod primitives;
pub mod route_synthesis;
pub mod scope_tree;

pub use attribution::{attribution_context_from_evidence, AttributionContext, AuthorityStatus};
pub use economics::{
    actor_node_for_primitive, economic_sheet_for_route, has_multi_venue_price_convergence,
    non_actor_venues, EconomicLeg, EconomicSheet,
};
pub use lib::{
    build_l3_structure, build_l3_structure_with_registry, L3StructuralQuality, L3Structure,
    L3UnsupportedReason,
};
pub use primitives::{
    RefusalReason, ResidualReason, StructuralInvariant, StructuralPrimitive, StructuralPrimitiveId,
    StructuralPrimitiveKind,
};
pub use scope_tree::{
    build_closed_value_system_scopes, build_initial_scope_tree, build_scope_tree, FlowScope,
    ScopeId, ScopeKind, ScopeStatus, ScopeTree,
};
