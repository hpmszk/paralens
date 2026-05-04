//! Internal logical endpoints for mint/burn arcs. Never equal [`Address::ZERO`] (§3.1 L3 spec).
use alloy_primitives::{address, Address};

/// Logical node backing `mint == true` edges (supply creation observed in raw `Transfer.from`).
pub const LOGICAL_MINT_SOURCE: Address = address!("0x0000000000000000000000000000000000000010");

/// Logical node backing `burn == true` edges (supply destruction observed in raw `Transfer.to`).
pub const LOGICAL_BURN_SINK: Address = address!("0x0000000000000000000000000000000000000020");

/// TVFG builder schema / algorithm revision (bump only on breaking semantics per L3 spec §17).
pub const TVFG_BUILDER_VERSION: u32 = 2;
