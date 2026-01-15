use super::primitives::{Address, BlockNumber, Hash};
use super::transfer::Transfer;
use serde::{Deserialize, Serialize};

/// Complete transaction context with all transfers.
#[derive(Clone, Serialize, Deserialize)]
pub struct TransactionContext {
    pub hash: Hash,
    pub block: BlockNumber,
    pub timestamp: u64,
    pub initiator: Address,
    pub subject: Address,
    pub transfers: Vec<Transfer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_used: Option<u64>,
    pub success: bool,
}

impl TransactionContext {
    /// All transfers involving the subject.
    pub fn subject_transfers(&self) -> impl Iterator<Item = &Transfer> {
        self.transfers.iter().filter(move |t| t.involves(&self.subject))
    }

    /// Transfers where subject is sender.
    pub fn outgoing(&self) -> impl Iterator<Item = &Transfer> {
        self.transfers.iter().filter(move |t| t.from == self.subject)
    }

    /// Transfers where subject is receiver.
    pub fn incoming(&self) -> impl Iterator<Item = &Transfer> {
        self.transfers.iter().filter(move |t| t.to == self.subject)
    }

    /// Count distinct assets involved for subject.
    pub fn asset_count(&self) -> usize {
        use std::collections::HashSet;
        self.subject_transfers()
            .map(|t| &t.asset.id)
            .collect::<HashSet<_>>()
            .len()
    }

    /// Unique assets involved for subject.
    pub fn unique_assets(&self) -> Vec<&super::asset::AssetId> {
        use std::collections::HashSet;
        self.subject_transfers()
            .map(|t| &t.asset.id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect()
    }
}

impl std::fmt::Debug for TransactionContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransactionContext")
            .field("hash", &self.hash)
            .field("block", &self.block)
            .field("subject", &self.subject)
            .field("transfers", &self.transfers.len())
            .field("success", &self.success)
            .finish()
    }
}
