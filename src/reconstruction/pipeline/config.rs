use crate::reconstruction::trace_rpc::{trace_rpc_url_from_env, ProviderId};

#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub trace_rpc_url: Option<String>,
    pub trace_provider_id: ProviderId,
    pub schema_version: u32,
    pub attribution_workers: usize,
}

impl PipelineConfig {
    pub fn from_env() -> Self {
        let trace_rpc_url = trace_rpc_url_from_env();
        let trace_provider_id = std::env::var("TRACE_PROVIDER_ID")
            .ok()
            .map(|value| ProviderId::from_env_value(&value))
            .unwrap_or(ProviderId::Chainnodes);
        let attribution_workers = std::env::var("ATTRIBUTION_WORKERS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(32);
        Self {
            trace_rpc_url,
            trace_provider_id,
            schema_version: 1,
            attribution_workers,
        }
    }
}
