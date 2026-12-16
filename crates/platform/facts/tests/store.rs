//! Fact store behaviour: round trips, immutability, validation, tip storage.

use alloy_primitives::{address, b256, Address, Bytes, B256, U256};
use paralens_facts::columnar::{from_parquet, rows_content_id, to_parquet};
use paralens_facts::store::{WriteOutcome, DEFAULT_PARTITION_WIDTH};
use paralens_facts::{
    BlockRange, CallType, Contract, Coverage, FactBatch, FactError, FactStore, Log, Table, Trace,
    TraceKind, Transaction,
};

fn h(n: u64) -> B256 {
    B256::from(U256::from(n + 1_000_000))
}

/// A valid chain of blocks `range` with one transaction, one log and one
/// contract creation in each block.
fn chain(range: BlockRange, salt: u64) -> FactBatch {
    let mut batch = FactBatch::new(range, &Table::ALL, Coverage { traces: true });
    for n in range.start..range.end {
        let hash = h(n * 7 + salt);
        let parent = if n == range.start {
            h(9_999)
        } else {
            h((n - 1) * 7 + salt)
        };
        let tx_hash = B256::from(U256::from(n));
        let deployer = address!("1111111111111111111111111111111111111111");
        let created = Address::from_word(B256::from(U256::from(n + 77)));
        batch.blocks.push(paralens_facts::Block {
            block_number: n,
            block_hash: hash,
            parent_hash: parent,
            timestamp: 1_700_000_000 + n * 12,
            miner: Address::ZERO,
            gas_used: 21_000,
            gas_limit: 30_000_000,
            base_fee_per_gas: Some(U256::from(7u64)),
            tx_count: 1,
        });
        batch.transactions.push(Transaction {
            block_number: n,
            block_hash: hash,
            tx_index: 0,
            tx_hash,
            from: deployer,
            to: None,
            value: U256::MAX,
            input: Bytes::from_static(&[0x60, 0x00]),
            nonce: n,
            gas_limit: 100_000,
            gas_price: None,
            tx_type: 2,
            status: Some(true),
            gas_used: Some(50_000),
            contract_address: Some(created),
        });
        batch.logs.push(Log {
            block_number: n,
            block_hash: hash,
            tx_index: 0,
            tx_hash,
            log_index: 0,
            address: created,
            topic0: Some(b256!(
                "ddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"
            )),
            topic1: None,
            topic2: None,
            topic3: None,
            data: Bytes::new(),
        });
        batch.traces.push(Trace {
            block_number: n,
            block_hash: hash,
            tx_index: Some(0),
            tx_hash: Some(tx_hash),
            trace_address: vec![],
            subtraces: 0,
            kind: TraceKind::Create,
            call_type: Some(CallType::Create),
            from: Some(deployer),
            to: Some(created),
            value: U256::ZERO,
            input: Some(Bytes::from_static(&[0x60, 0x00])),
            output: Some(Bytes::from_static(&[0x00])),
            gas_used: Some(1),
            error: None,
        });
        batch.contracts.push(Contract::new(
            n,
            hash,
            0,
            tx_hash,
            vec![],
            created,
            deployer,
            deployer,
            Bytes::from_static(&[0x00]),
            Some(&[0x60, 0x00]),
        ));
    }
    batch
}

#[test]
fn rows_round_trip_through_parquet() {
    let batch = chain(BlockRange::new(0, 3), 0);
    let bytes = to_parquet(&batch.transactions).unwrap();
    let back: Vec<Transaction> = from_parquet(bytes).unwrap();
    assert_eq!(back, batch.transactions);
    let bytes = to_parquet(&batch.traces).unwrap();
    let back: Vec<Trace> = from_parquet(bytes).unwrap();
    assert_eq!(back, batch.traces);
    assert_eq!(back[0].value, U256::ZERO);
    // U256::MAX survives the decimal-string encoding.
    assert_eq!(
        from_parquet::<Transaction>(to_parquet(&batch.transactions).unwrap()).unwrap()[0].value,
        U256::MAX
    );
}

#[test]
fn content_id_depends_on_rows_only() {
    let a = chain(BlockRange::new(0, 3), 0);
    let b = chain(BlockRange::new(0, 3), 0);
    let c = chain(BlockRange::new(0, 3), 1);
    assert_eq!(rows_content_id(&a.blocks), rows_content_id(&b.blocks));
    assert_ne!(rows_content_id(&a.blocks), rows_content_id(&c.blocks));
}

#[test]
fn partitions_are_written_once_and_never_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let part = BlockRange::new(4, 8);
    let first = store.write_batch(&chain(part, 0), "test").unwrap();
    assert!(first.iter().all(|o| matches!(o, WriteOutcome::Written(_))));
    assert_eq!(first.len(), 5);

    // Same rows again: a no-op.
    let again = store.write_batch(&chain(part, 0), "test").unwrap();
    assert!(again
        .iter()
        .all(|o| matches!(o, WriteOutcome::AlreadyPresent(_))));

    // Different rows for a finalized partition: refused.
    let err = store.write_batch(&chain(part, 3), "test").unwrap_err();
    assert!(matches!(err, FactError::ImmutableConflict { .. }), "{err}");

    let back = store.read_batch(part, &Table::ALL).unwrap();
    let mut expected = chain(part, 0);
    expected.normalize();
    assert_eq!(back.blocks, expected.blocks);
    assert_eq!(back.contracts, expected.contracts);
    assert_eq!(store.partitions(Table::Blocks).unwrap(), vec![part]);
}

#[test]
fn trace_coverage_may_complete_a_partition_but_not_change_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let part = BlockRange::new(0, 4);
    let full = chain(part, 0);

    // First written by a source without traces: no traces, top-level contracts only.
    let mut no_traces = full.clone();
    no_traces.coverage.traces = false;
    no_traces.traces.clear();
    no_traces.contracts.truncate(2);
    store.write_batch(&no_traces, "rpc").unwrap();

    // A tracing source completes it; blocks/txs/logs are unchanged and stay put.
    let outcomes = store.write_batch(&full, "hypersync").unwrap();
    let written: Vec<&str> = outcomes
        .iter()
        .filter_map(|o| match o {
            WriteOutcome::Written(m) => Some(m.table.as_str()),
            WriteOutcome::AlreadyPresent(_) => None,
        })
        .collect();
    assert_eq!(written, vec!["traces", "contracts"]);
    let m = store
        .dataset()
        .manifest("contracts", part)
        .unwrap()
        .unwrap();
    assert!(m.coverage.traces);
    assert!(m.inputs.contains_key("supersedes"));

    // Going back to less coverage is refused.
    assert!(matches!(
        store.write_batch(&no_traces, "rpc"),
        Err(FactError::ImmutableConflict { .. })
    ));
}

#[test]
fn layout_is_fixed_at_creation() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, None).unwrap();
    assert_eq!(store.layout().partition_width, DEFAULT_PARTITION_WIDTH);
    assert!(FactStore::open(dir.path(), 1, Some(10)).is_err());
    assert!(FactStore::open(dir.path(), 1, Some(DEFAULT_PARTITION_WIDTH)).is_ok());
    let partial = store.write_batch(&chain(BlockRange::new(0, 3), 0), "test");
    assert!(matches!(partial, Err(FactError::Layout(_))));
}

#[test]
fn invalid_batches_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let part = BlockRange::new(0, 4);

    let mut broken_chain = chain(part, 0);
    broken_chain.blocks[2].parent_hash = B256::ZERO;
    assert!(matches!(
        store.write_batch(&broken_chain, "test"),
        Err(FactError::Invalid(_))
    ));

    let mut missing_tx = chain(part, 0);
    missing_tx.transactions.pop();
    assert!(store.write_batch(&missing_tx, "test").is_err());

    let mut bad_code_hash = chain(part, 0);
    bad_code_hash.contracts[0].code_hash = B256::ZERO;
    assert!(store.write_batch(&bad_code_hash, "test").is_err());

    let mut wrong_block = chain(part, 0);
    wrong_block.logs[0].block_hash = B256::ZERO;
    assert!(store.write_batch(&wrong_block, "test").is_err());

    let mut no_trace_source = chain(part, 0);
    no_trace_source.coverage.traces = false;
    assert!(store.write_batch(&no_trace_source, "test").is_err());

    assert!(store.partitions(Table::Blocks).unwrap().is_empty());
    assert!(store.partitions(Table::Logs).unwrap().is_empty());
}

#[test]
fn hash_chain_breaks_between_partitions_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let whole = chain(BlockRange::new(0, 8), 0);
    store
        .write_batch(&whole.slice(BlockRange::new(0, 4)), "test")
        .unwrap();
    store
        .write_batch(&whole.slice(BlockRange::new(4, 8)), "test")
        .unwrap();
    assert!(store.chain_breaks().unwrap().is_empty());

    // A partition from a different chain (salt) does not link.
    let other = chain(BlockRange::new(8, 12), 5);
    store.write_batch(&other, "test").unwrap();
    assert_eq!(
        store.chain_breaks().unwrap(),
        vec![(BlockRange::new(4, 8), BlockRange::new(8, 12))]
    );
    assert_eq!(store.committed_hash(7).unwrap(), Some(h(7 * 7)));
    assert_eq!(store.committed_hash(5).unwrap(), Some(h(5 * 7)));
    assert_eq!(store.committed_hash(100).unwrap(), None);
}

#[test]
fn provisional_blocks_are_stored_by_number_and_hash() {
    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 8453, Some(4)).unwrap();
    let one = chain(BlockRange::new(10, 11), 0);
    store.put_provisional(&one).unwrap();
    let held = store.provisional().unwrap();
    assert_eq!(held.len(), 1);
    let (n, hash) = held.into_iter().next().unwrap();
    assert_eq!((n, hash), (10, h(70)));
    assert_eq!(store.get_provisional(n, hash).unwrap().blocks, one.blocks);
    store.remove_provisional(n, hash).unwrap();
    assert!(store.provisional().unwrap().is_empty());
    // Two blocks are not one provisional block.
    assert!(store
        .put_provisional(&chain(BlockRange::new(10, 12), 0))
        .is_err());
}

#[test]
fn derived_partitions_are_replaced_only_when_their_inputs_change() {
    use paralens_facts::store::WriteMeta;
    let dir = tempfile::tempdir().unwrap();
    let ds = paralens_facts::Dataset::new(dir.path().join("derived"));
    let range = BlockRange::new(0, 4);
    let a = chain(range, 0).blocks;
    let b = chain(range, 7).blocks;
    let meta = |input: &str| WriteMeta {
        chain_id: 1,
        source: "derived@1".into(),
        inputs: [("contracts".to_string(), input.to_string())].into(),
        ..WriteMeta::default()
    };
    assert!(matches!(
        ds.write(range, &a, &meta("blake3:old")).unwrap(),
        WriteOutcome::Written(_)
    ));
    // Same inputs, different rows: non-determinism, refused.
    assert!(ds.write(range, &b, &meta("blake3:old")).is_err());
    // New inputs (an upstream coverage upgrade): the partition was stale.
    let WriteOutcome::Written(m) = ds.write(range, &b, &meta("blake3:new")).unwrap() else {
        panic!("expected a replacement");
    };
    assert_eq!(m.inputs.get("supersedes"), Some(&rows_content_id(&a)));
    // Raw facts (no inputs) keep the strict rule.
    let raw = paralens_facts::Dataset::new(dir.path().join("raw"));
    raw.write(range, &a, &WriteMeta::default()).unwrap();
    assert!(raw.write(range, &b, &WriteMeta::default()).is_err());
}
