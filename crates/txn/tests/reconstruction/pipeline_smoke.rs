use alloy_primitives::{address, b256, U256};
use async_trait::async_trait;
use paralens_txn::reconstruction::attribution::DataQuality;
use paralens_txn::reconstruction::cache::MemoryTraceCache;
use paralens_txn::reconstruction::pipeline::PipelineRunner;
use paralens_txn::reconstruction::trace_rpc::{
    NormalizedCallFrame, ProviderId, TraceError, TraceRpc,
};
use paralens_txn::reconstruction::RawTransaction;
use std::sync::Arc;

#[derive(Clone)]
struct EmptyTrace;

#[async_trait]
impl TraceRpc for EmptyTrace {
    async fn trace_transaction(
        &self,
        _tx_hash: alloy_primitives::B256,
    ) -> Result<NormalizedCallFrame, TraceError> {
        Ok(NormalizedCallFrame {
            call_type: paralens_txn::reconstruction::attribution::CallType::TopLevel,
            from: address!("1000000000000000000000000000000000000000"),
            to: Some(address!("2000000000000000000000000000000000000000")),
            value: U256::ZERO,
            sighash: None,
            input: None,
            gas: U256::ZERO,
            gas_used: U256::ZERO,
            error: None,
            revert_reason: None,
            calls: Vec::new(),
            logs: Vec::new(),
        })
    }
    fn provider_id(&self) -> ProviderId {
        ProviderId::Custom("mock".to_string())
    }
}

#[tokio::test]
async fn pipeline_always_uses_truth_path() {
    let raw = RawTransaction {
        hash: b256!("0000000000000000000000000000000000000000000000000000000000000004"),
        block_number: 1,
        tx_index: 0,
        from: address!("1000000000000000000000000000000000000000"),
        to: Some(address!("2000000000000000000000000000000000000000")),
        value: U256::from(1),
        gas_used: U256::from(21_000),
        effective_gas_price: U256::from(1),
        base_fee: None,
        miner: None,
        status: 1,
        logs: Vec::new(),
        traces: Vec::new(),
    };
    let runner = PipelineRunner::new(Arc::new(EmptyTrace), Arc::new(MemoryTraceCache::new()), 1);
    let (movements, quality) = runner.run(&raw, false).await.unwrap();
    assert_eq!(quality, DataQuality::Canonical);
    assert_eq!(movements.len(), 1);
}
