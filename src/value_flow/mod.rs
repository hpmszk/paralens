//! L3 Transaction Value Flow Graph (TVFG) — authoritative value-flow backbone for motifs.
#![forbid(unsafe_code)]

mod builder;
pub mod chain_spec;
mod constants;
pub mod errors;
pub mod projections;
pub mod traversal;
pub mod tvfg;

pub use builder::build_tvfg;
pub use chain_spec::ChainSpec;
pub use errors::TvfgBuildError;
pub use projections::{canonical_address, erc20_asset_id, tvfg_asset_id};
pub use tvfg::{
    AssetKind, Edge, EdgeKind, FlowStats, IdentityAnnotation, IdentityKind, LaneId, Node, Role,
    TransactionValueFlow, TxContext,
};
pub use traversal::{
    collect_path_transfer_refs_pairwise, path_exists_through_conduits, residual_deltas_stub,
};

#[cfg(test)]
mod tests;
