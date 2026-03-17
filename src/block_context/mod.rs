//! Block-level context scaffold.
//!
//! STEP 1 SCAFFOLD ONLY:
//! - Types and signatures only.
//! - No construction logic.
//! This module will host block-level aggregation and cross-tx
//! analysis in later phases without affecting current behavior.

use crate::engine::ExecutionOutcome;
use crate::semantic::SemanticClassification;
use crate::pnl::TransactionPnL;

/// Minimal reference to a transaction within a block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TxRef {
    pub hash: String,
    pub index: u64,
}

/// Block-level view built from per-transaction outputs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockContext {
    pub block_number: u64,
    pub transactions: Vec<TxRef>,
}

/// Inputs required to build a block context entry for one transaction.
#[derive(Clone, Debug)]
pub struct BlockContextInput<'a> {
    pub tx_hash: &'a str,
    pub index: u64,
    pub outcome: &'a ExecutionOutcome,
    pub semantic: &'a SemanticClassification,
    pub pnl: Option<&'a TransactionPnL>,
}

/// Build a block-level context from per-transaction inputs.
///
/// STEP 1: this function is intentionally unimplemented. Any use before
/// Phase 4 wiring would be a bug and must be made explicit.
pub fn build_block_context<'a>(
    _block_number: u64,
    _txs: &[BlockContextInput<'a>],
) -> BlockContext {
    unimplemented!("build_block_context is not implemented yet (Phase 4 feature)");
}

