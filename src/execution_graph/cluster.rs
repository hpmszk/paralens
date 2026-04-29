use std::collections::BTreeSet;

use alloy_primitives::Address;

use crate::enrichment::enriched_transfer::TransferRef;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    pub id: ClusterId,
    pub trace_path_prefix: TracePath,
    pub frame_span: (usize, usize),
    pub transfer_refs: Vec<TransferRef>,
    pub participating_addresses: BTreeSet<Address>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClusterId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TracePath(pub Vec<u32>);

impl TracePath {
    pub fn depth(&self) -> usize {
        self.0.len()
    }

    pub fn is_prefix_of(&self, other: &TracePath) -> bool {
        other.0.starts_with(&self.0)
    }

    pub fn is_prefix_related(&self, other: &TracePath) -> bool {
        self.is_prefix_of(other) || other.is_prefix_of(self)
    }

    pub fn direct_child_extension(&self, other: &TracePath) -> Option<u32> {
        if other.0.len() == self.0.len() + 1 && other.0.starts_with(&self.0) {
            other.0.last().copied()
        } else {
            None
        }
    }
}
