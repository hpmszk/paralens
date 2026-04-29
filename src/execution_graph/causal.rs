use alloy_primitives::Address;

use crate::execution_graph::cluster::ClusterId;
use crate::reconstruction::AssetId;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CausalEdge {
    pub from: ClusterId,
    pub to: ClusterId,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    FrameContains,
    AssetHandoff { asset: AssetId, via: Address },
}
