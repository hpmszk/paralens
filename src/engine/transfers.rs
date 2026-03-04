//! Layer 2: Canonical transfers.
use alloy_primitives::{Address, B256, U256};
use crate::engine::hash;
use crate::engine::reconstruction::{AssetId, Movement};

#[derive(Clone, Debug)]
pub struct Transfer {
    pub transfer_id: u64,
    pub from: Address,
    pub to: Address,
    pub asset: AssetId,
    pub amount: U256,
    pub execution_index: u32,
    pub call_depth: u16,     
 
}

pub fn movements_to_transfers(movements: &[Movement], tx_hash: B256) -> Vec<Transfer> {
    let h: [u8; 32] = tx_hash.0;
    movements
        .iter()
        // Self-transfers carry no economic signal and only inflate gross flow metrics.
        .filter(|m| m.from != m.to)
        .map(|m| Transfer {
            transfer_id: hash::movement_id(&h, m.execution_index),
            from: m.from,
            to: m.to,
            asset: m.asset,
            amount: m.amount,
            execution_index: m.execution_index,
            call_depth: m.call_depth,
        })
        .collect()
}
