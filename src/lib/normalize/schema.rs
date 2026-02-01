//! Chain-agnostic action schema for actions.normalized.v1 (Purpose §9).

use serde::{Deserialize, Serialize};

/// Output topic for normalized actions.
pub const NORMALIZED_ACTIONS_TOPIC: &str = "actions.normalized.v1";

/// Action type in the normalized model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum NormalizedActionType {
    Transfer,
    Swap,
    ContractCall,
    InternalCall,
}

/// Normalized action: chain-agnostic representation of an on-chain action.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NormalizedAction {
    pub action_id: String,
    /// Chain identifier (e.g. "ethereum", "optimism").
    pub chain: String,
    pub r#type: NormalizedActionType,
    pub from: String,
    pub to: String,
    /// Asset kind: ETH, ERC20, ERC721.
    pub asset: String,
    pub asset_address: String,
    /// Decimal string value.
    pub value: String,
    pub tx_hash: String,
    pub block_number: i64,
    pub timestamp: i64,
    #[serde(default)]
    pub gas_used: Option<i64>,
    #[serde(default)]
    pub contract: Option<String>,
}
