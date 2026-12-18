use crate::reconstruction::trace_rpc::{
    trace_provider_id_from_env, trace_rpc_url_from_env, ProviderId,
};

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
        let trace_provider_id = trace_provider_id_from_env();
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
