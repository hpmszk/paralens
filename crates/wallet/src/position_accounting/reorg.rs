//! Reorg planning for deterministic accounting replay.

use alloy_primitives::B256;

use crate::position_accounting::replay::{ReplayCursor, ReplayError};
use crate::position_accounting::storage::PositionStore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReorgPlan {
    pub common_ancestor: ReplayCursor,
    pub reverted_blocks: Vec<B256>,
    pub replay_from_block: u64,
}

pub trait ReorgHandler {
    fn plan_reorg(
        &self,
        store: &dyn PositionStore,
        new_head_parent: B256,
    ) -> Result<Option<ReorgPlan>, ReplayError>;

    fn rollback_to_common_ancestor(
        &self,
        store: &mut dyn PositionStore,
        plan: &ReorgPlan,
    ) -> Result<(), ReplayError>;
}
