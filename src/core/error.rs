//! Centralized error types for the transaction classifier.

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Address error: {0}")]
    Address(#[from] AddressError),

    #[error("Hash error: {0}")]
    Hash(#[from] HashError),

    #[error("Decode error: {0}")]
    Decode(#[from] DecodeError),

    #[error("Build error: {0}")]
    Build(#[from] BuildError),

    #[error("Metadata error: {0}")]
    Metadata(#[from] MetadataError),

    #[error("Client error: {0}")]
    Client(#[from] ClientError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("TOML error: {0}")]
    Toml(#[from] toml::de::Error),
}

#[derive(Debug, Error)]
pub enum AddressError {
    #[error("Invalid hex string: {0}")]
    InvalidHex(String),

    #[error("Invalid length: expected {expected}, got {got}")]
    InvalidLength { expected: usize, got: usize },
}

#[derive(Debug, Error)]
pub enum HashError {
    #[error("Invalid hex string: {0}")]
    InvalidHex(String),

    #[error("Invalid length: expected {expected}, got {got}")]
    InvalidLength { expected: usize, got: usize },
}

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Invalid topic count: expected {expected}, got {got}")]
    InvalidTopicCount { expected: usize, got: usize },

    #[error("Insufficient data: expected at least {expected} bytes, got {got}")]
    InsufficientData { expected: usize, got: usize },

    #[error("Invalid data encoding")]
    InvalidEncoding,

    #[error("Array length mismatch: ids={ids_len}, values={values_len}")]
    ArrayLengthMismatch { ids_len: usize, values_len: usize },

    #[error("Offset out of bounds: offset={offset}, data_len={data_len}")]
    OffsetOutOfBounds { offset: usize, data_len: usize },
}

#[derive(Debug, Error)]
pub enum BuildError {
    #[error("Transaction not found: {0}")]
    TransactionNotFound(String),

    #[error("Block not found for transaction: {0}")]
    BlockNotFound(String),

    #[error("Invalid transaction data: {0}")]
    InvalidData(String),
}

#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("Failed to load metadata: {0}")]
    LoadFailed(String),

    #[error("Invalid config format: {0}")]
    InvalidConfig(String),
}

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Invalid response: {0}")]
    InvalidResponse(String),

    #[error("Rate limit exceeded")]
    RateLimitExceeded,
}
