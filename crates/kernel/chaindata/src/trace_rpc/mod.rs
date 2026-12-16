use alloy_primitives::B256;
use async_trait::async_trait;
use thiserror::Error;

pub mod from_flat;
pub mod geth;
pub mod normalize;
pub mod schema;
pub mod synthesize;

pub use from_flat::{build_call_tree, FlatTrace};
pub use geth::{
    infer_provider_from_url, trace_provider_id_for_url, trace_provider_id_from_env,
    trace_rpc_url_from_env, GethTraceClient,
};
pub use normalize::{normalize_call_frame, NormalizedCallFrame, NormalizedCallFrameLog};
pub use schema::{JsonRpcEnvelope, RpcCallFrame, RpcCallFrameLog};
pub use synthesize::{project_call_tree, synthesize_raw_traces};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProviderId {
    Chainnodes,
    Alchemy,
    QuickNode,
    Erigon,
    Custom(String),
}

impl ProviderId {
    pub fn from_env_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "chainnodes" => Self::Chainnodes,
            "alchemy" => Self::Alchemy,
            "quicknode" | "quiknode" => Self::QuickNode,
            "erigon" => Self::Erigon,
            other => Self::Custom(other.to_string()),
        }
    }

    /// Slug used when labeling on-disk RPC/trace cache records.
    pub fn store_slug(&self) -> &str {
        match self {
            Self::Chainnodes => "chainnodes",
            Self::Alchemy => "alchemy",
            Self::QuickNode => "quicknode",
            Self::Erigon => "erigon",
            Self::Custom(name) => name.as_str(),
        }
    }
}

#[derive(Debug, Error)]
pub enum TraceError {
    #[error("trace RPC network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("trace RPC JSON-RPC error {code}: {message}")]
    JsonRpc { code: i64, message: String },
    #[error("trace RPC decode error: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("empty trace response")]
    Empty,
    #[error("trace RPC unavailable after retries")]
    Timeout,
    #[error(
        "trace RPC URL not configured: set TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY (see .env.example). ETH_RPC_URL is not used for debug_traceTransaction."
    )]
    MissingUrl,
}

#[async_trait]
pub trait TraceRpc: Send + Sync {
    async fn trace_transaction(&self, tx_hash: B256) -> Result<NormalizedCallFrame, TraceError>;
    fn provider_id(&self) -> ProviderId;
}
