//! Geth-compatible trace RPC boundary.

pub mod normalize;
pub mod rpc;
pub mod schema;

pub use normalize::{normalize_call_frame, NormalizedCallFrame, NormalizedCallFrameLog};
pub use rpc::{trace_rpc_url_from_env, GethTraceClient, ProviderId, TraceError, TraceRpc};
pub use schema::{JsonRpcEnvelope, RpcCallFrame, RpcCallFrameLog};
