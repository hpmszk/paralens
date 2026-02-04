use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Chain {
    pub id: i32,
    pub chain_id: i32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct LastProcessedBlock {
    pub id: i32,
    // References chains.id (row id for the chain)
    pub chain_id: i32,
    // References tokens.id (row id for the token we are indexing)
    pub token_id: i32,
    // Last fully processed block number for this (chain, token)
    pub block_number: i64,
    // Timestamp of the last processed block (UTC)
    pub timestamp: DateTime<Utc>,
}
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Block {
    pub id: i32,
    pub chain_id: i32,
    pub block_number: i64,
    pub block_hash: String,
    pub timestamp: DateTime<Utc>,
    pub canonical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Token {
    pub id: i32,
    pub chain_id: i32,
    pub token_address: String,
    pub symbol: Option<String>,
    pub decimals: Option<i32>,
    pub name: Option<String>,
}

/// API response from eth-labels (e.g. Etherscan).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EthLabelAccount {
    pub address: String,
    pub chain_id: i64,
    pub label: String,
    #[serde(default)]
    pub name_tag: Option<String>,
}

/// Row from address_labels table (BYTEA address).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct AddressLabel {
    pub chain_id: i64,
    pub address: Vec<u8>,
    pub label: String,
    pub name_tag: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct KnownAddress {
    pub id: i32,
    pub chain_id: i32,
    pub address: String,
    pub label: Option<String>,
    pub category: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RuleMetadata {
    pub id: i32,
    pub rule_id: String,
    pub version: String,
    pub description: Option<String>,
    pub window: String,
    pub severity_min: rust_decimal::Decimal,
    pub severity_max: rust_decimal::Decimal,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct TokenEvent {
    pub id: i32,
    pub block_id: i32,
    pub token_id: i32,
    pub transaction_hash: String,
    pub log_index: i32,
    pub from_address: Option<String>,
    pub to_address: Option<String>,
    pub amount: rust_decimal::Decimal,
    pub timestamp: DateTime<Utc>,
    pub event_type: String,
}
