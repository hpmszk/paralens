use crate::core::types::{Address, Amount, AssetId, Transfer};
use ahash::AHashMap;
use std::hash::Hash;

#[derive(Hash, Eq, PartialEq)]
struct TransferKey {
    from: Address,
    to: Address,
    asset_id: AssetId,
    amount: Amount,
}

/// Deduplicates transfers by (from, to, asset, amount); keeps higher-priority source.
pub struct TransferDeduplicator {
    seen: AHashMap<TransferKey, u8>,
}

impl Default for TransferDeduplicator {
    fn default() -> Self {
        Self::new()
    }
}

impl TransferDeduplicator {
    pub fn new() -> Self {
        Self {
            seen: AHashMap::new(),
        }
    }

    pub fn should_include(&mut self, transfer: &Transfer) -> bool {
        let key = TransferKey {
            from: transfer.from,
            to: transfer.to,
            asset_id: transfer.asset.id.clone(),
            amount: transfer.amount,
        };
        let priority = transfer.source.priority();
        match self.seen.get(&key) {
            None => {
                self.seen.insert(key, priority);
                true
            }
            Some(&existing) => {
                if priority < existing {
                    self.seen.insert(key, priority);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.seen.clear();
    }
}
