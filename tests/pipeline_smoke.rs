use std::sync::Arc;

use alloy_primitives::{Address, B256, U256};
use async_trait::async_trait;
use paralens::attribution::attribute_from_call_tree;
use paralens::engine::{RawLog, RawTransaction};
use paralens::tracing::schema::{JsonRpcEnvelope, RpcCallFrame};
use paralens::tracing::{normalize_call_frame, NormalizedCallFrame, TraceError, TraceRpc};
use paralens::{DataQuality, MemoryTraceCache, PipelineRunner, ProviderId};

#[derive(Clone)]
struct MockTraceRpc {
    root: NormalizedCallFrame,
}

#[async_trait]
impl TraceRpc for MockTraceRpc {
    async fn trace_transaction(&self, _tx_hash: B256) -> Result<NormalizedCallFrame, TraceError> {
        Ok(self.root.clone())
    }

    fn provider_id(&self) -> ProviderId {
        ProviderId::Custom("mock".to_string())
    }
}

fn root_from_fixture() -> NormalizedCallFrame {
    let fixture = include_str!("fixtures/attribution/0x897984b6_withlog.fixture");
    let envelope: JsonRpcEnvelope<RpcCallFrame> = serde_json::from_str(fixture).unwrap();
    normalize_call_frame(envelope.into_result())
}

fn raw_logs_from_root(root: &NormalizedCallFrame) -> Vec<RawLog> {
    let attr = attribute_from_call_tree(root);
    attr.attributed_logs
        .iter()
        .map(|log| RawLog {
            address: log.address,
            topics: log
                .topics
                .iter()
                .map(|topic| {
                    let mut out = [0u8; 32];
                    out.copy_from_slice(topic.as_slice());
                    out
                })
                .collect(),
            data: log.data.clone(),
            log_index: log.log_index,
        })
        .collect()
}

#[tokio::test]
async fn pipeline_runs_truth_path_with_mock_trace_rpc() {
    let root = root_from_fixture();
    let raw = RawTransaction {
        hash: B256::from([9u8; 32]),
        block_number: 1,
        tx_index: 0,
        from: Address::ZERO,
        to: None,
        value: U256::ZERO,
        gas_used: U256::ZERO,
        effective_gas_price: U256::ZERO,
        base_fee: None,
        miner: None,
        status: 1,
        logs: raw_logs_from_root(&root),
        traces: vec![],
    };

    let runner = PipelineRunner::new(
        Arc::new(MockTraceRpc { root }),
        Arc::new(MemoryTraceCache::new()),
        1,
    );
    let (movements, quality) = runner.run(&raw, true).await.unwrap();

    assert_eq!(quality, DataQuality::Canonical);
    assert!(!movements.is_empty());
    for (idx, movement) in movements.iter().enumerate() {
        assert_eq!(movement.execution_index, idx as u32);
        assert!(!movement.origin_uncertain);
    }
}
