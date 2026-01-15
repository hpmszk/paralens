use super::asset::Asset;
use super::primitives::{Address, Amount};
use serde::{Deserialize, Serialize};

/// A single asset transfer between two addresses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub index: usize,
    pub from: Address,
    pub to: Address,
    pub asset: Asset,
    pub amount: Amount,
    pub source: TransferSource,
    pub timestamp: u64,
}

impl Transfer {
    pub fn is_mint(&self) -> bool {
        self.from == Address::ZERO
    }

    pub fn is_burn(&self) -> bool {
        self.to == Address::ZERO
    }

    pub fn involves(&self, address: &Address) -> bool {
        &self.from == address || &self.to == address
    }

    pub fn involves_zero(&self) -> bool {
        self.is_mint() || self.is_burn()
    }
}

impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Transfer({} -> {}, {} {}, {:?})",
            self.from, self.to, self.amount, self.asset.symbol, self.source
        )
    }
}

/// Source of transfer detection (for deduplication).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransferSource {
    TxValue,
    Log { log_index: u32 },
    Trace { trace_address: Vec<u32> },
}

impl TransferSource {
    /// Priority for deduplication (lower = higher priority).
    pub fn priority(&self) -> u8 {
        match self {
            Self::TxValue => 0,
            Self::Log { .. } => 1,
            Self::Trace { .. } => 2,
        }
    }
}
