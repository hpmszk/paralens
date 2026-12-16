use super::*;
use alloy_primitives::{B256, U256};
use paralens_facts::{Block, Coverage, FactBatch, Table, Transaction};
use paralens_findings::Family;

/// A minimal ERC-20 dispatcher (every selector compared with PUSH4 … EQ).
fn erc20_code() -> Bytes {
    let mut code = vec![0x60, 0x00, 0x35, 0x60, 0xe0, 0x1c];
    for sig in paralens_bytecode::Interface::Erc20.signatures() {
        code.push(0x80);
        code.push(0x63);
        code.extend(paralens_bytecode::Selector::of(sig).0);
        code.extend([0x14, 0x60, 0x10, 0x57]);
    }
    code.push(0x00);
    Bytes::from(code)
}

fn partition_with_a_token(width: u64) -> FactBatch {
    let range = BlockRange::new(0, width);
    let mut b = FactBatch::new(
        range,
        &[Table::Blocks, Table::Transactions, Table::Contracts],
        Coverage::default(),
    );
    for n in 0..width {
        let hash = B256::from(U256::from(n + 1));
        b.blocks.push(Block {
            block_number: n,
            block_hash: hash,
            parent_hash: if n == 0 {
                B256::ZERO
            } else {
                B256::from(U256::from(n))
            },
            timestamp: n,
            miner: Address::ZERO,
            gas_used: 0,
            gas_limit: 0,
            base_fee_per_gas: None,
            tx_count: u32::from(n == 1),
        });
    }
    let deployer = Address::repeat_byte(0xd1);
    let token = Address::repeat_byte(0x70);
    let tx_hash = B256::repeat_byte(0xaa);
    b.transactions.push(Transaction {
        block_number: 1,
        block_hash: B256::from(U256::from(2)),
        tx_index: 0,
        tx_hash,
        from: deployer,
        to: None,
        value: U256::ZERO,
        input: Bytes::new(),
        nonce: 0,
        gas_limit: 0,
        gas_price: None,
        tx_type: 2,
        status: Some(true),
        gas_used: None,
        contract_address: Some(token),
    });
    b.contracts.push(Contract::new(
        1,
        B256::from(U256::from(2)),
        0,
        tx_hash,
        Vec::new(),
        token,
        deployer,
        deployer,
        erc20_code(),
        None,
    ));
    b
}

#[tokio::test]
async fn rules_job_runs_once_and_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let facts = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    facts
        .write_batch(&partition_with_a_token(4), "test")
        .unwrap();
    let range = BlockRange::new(0, 4);

    let out = run_partition(&RulesJob, &facts, dir.path(), range, &StaticCode::default())
        .await
        .unwrap();
    assert!(
        matches!(out, RunOutcome::Written { findings: 1, .. }),
        "{out:?}"
    );
    let again = run_partition(&RulesJob, &facts, dir.path(), range, &StaticCode::default())
        .await
        .unwrap();
    assert!(matches!(
        again,
        RunOutcome::AlreadyPresent { findings: 1, .. }
    ));

    let index = FindingsIndex::load(dir.path(), &Serving::current(), &[1]).unwrap();
    let found = index.get(1, Address::repeat_byte(0x70));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].family(), Family::Erc20Token);
    assert_eq!(found[0].as_of_block(), 1, "as of the deployment block");
    // A job version that is not served is not visible.
    let none = FindingsIndex::load(dir.path(), &Serving::default(), &[1]).unwrap();
    assert!(none.is_empty());
}

/// A job whose output changed without a version bump.
struct Drifting(bool);

impl Job for Drifting {
    fn name(&self) -> &'static str {
        "test.drifting"
    }
    fn version(&self) -> &'static str {
        "0.0.1"
    }
    fn run(&self, input: &JobInput) -> Vec<Finding> {
        if !self.0 {
            return Vec::new();
        }
        let c = &input.contracts[0];
        vec![Finding::new(
            Subject {
                chain_id: 1,
                address: c.address,
            },
            Family::Unknown,
            paralens_findings::Basis::Observed,
            vec![paralens_findings::Evidence::Bytecode {
                code_hash: c.code_hash,
                detail: "x".into(),
            }],
            self.producer(),
            1,
        )
        .unwrap()]
    }
}

#[tokio::test]
async fn changed_output_without_a_version_bump_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let facts = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    facts
        .write_batch(&partition_with_a_token(4), "test")
        .unwrap();
    let range = BlockRange::new(0, 4);
    run_partition(
        &Drifting(false),
        &facts,
        dir.path(),
        range,
        &StaticCode::default(),
    )
    .await
    .unwrap();
    let err = run_partition(
        &Drifting(true),
        &facts,
        dir.path(),
        range,
        &StaticCode::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, JobError::NonDeterministic { .. }), "{err}");
}

#[tokio::test]
async fn behaviour_job_needs_features() {
    let dir = tempfile::tempdir().unwrap();
    let facts = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    facts
        .write_batch(&partition_with_a_token(4), "test")
        .unwrap();
    // No features built: refuse, rather than store an empty run that reads
    // as "checked, nothing found".
    let err = run_partition(
        &BehaviourJob,
        &facts,
        dir.path(),
        BlockRange::new(0, 4),
        &StaticCode::default(),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("features build"), "{err}");
    // The rules job reads no features and runs.
    let out = run_partition(
        &RulesJob,
        &facts,
        dir.path(),
        BlockRange::new(0, 4),
        &StaticCode::default(),
    )
    .await
    .unwrap();
    assert!(matches!(out, RunOutcome::Written { .. }));
}

#[test]
fn jobs_are_found_by_name() {
    assert!(job_by_name("classify.rules").is_some());
    assert!(job_by_name("classify.behaviour").is_some());
    assert!(job_by_name("nope").is_none());
    let served = Serving::current();
    assert_eq!(served.jobs.len(), 2);
}

#[tokio::test]
async fn a_run_over_upgraded_inputs_replaces_the_stale_one() {
    let dir = tempfile::tempdir().unwrap();
    let facts = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    facts
        .write_batch(&partition_with_a_token(4), "test")
        .unwrap();
    let range = BlockRange::new(0, 4);
    let store = FindingsStore::new(dir.path());
    let inputs = |c: &str| [("contracts".to_string(), c.to_string())].into();
    let job = Drifting(false);
    store
        .write(&job, 1, range, &[], inputs("blake3:old"))
        .unwrap();
    let input = JobInput {
        chain_id: 1,
        range,
        contracts: facts.dataset().read(range).unwrap(),
        activity: Vec::new(),
        pulls: Vec::new(),
        code: BTreeMap::new(),
    };
    let more = Drifting(true).run(&input);
    // Same inputs: refused. New inputs: replaced.
    assert!(matches!(
        store.write(&job, 1, range, &more, inputs("blake3:old")),
        Err(JobError::NonDeterministic { .. })
    ));
    assert!(matches!(
        store
            .write(&job, 1, range, &more, inputs("blake3:new"))
            .unwrap(),
        RunOutcome::Written { findings: 1, .. }
    ));
}

#[tokio::test]
async fn rules_job_classifies_a_clone_through_its_implementation() {
    let dir = tempfile::tempdir().unwrap();
    let facts = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let implementation = Address::repeat_byte(0x1e);
    let clone = Address::repeat_byte(0xc1);
    let mut batch = partition_with_a_token(4);
    let mut clone_code = paralens_bytecode::parse_hex("363d3d373d3d3d363d73").unwrap();
    clone_code.extend(implementation.as_slice());
    clone_code.extend(paralens_bytecode::parse_hex("5af43d82803e903d91602b57fd5bf3").unwrap());
    let token = batch.contracts[0].clone();
    batch.contracts.push(Contract::new(
        token.block_number,
        token.block_hash,
        token.tx_index,
        token.tx_hash,
        vec![0],
        clone,
        token.deployer,
        token.address,
        clone_code.into(),
        None,
    ));
    facts.write_batch(&batch, "test").unwrap();
    let range = BlockRange::new(0, 4);

    // The rules job asks for the implementation's code, and only that.
    let code = StaticCode([(implementation, erc20_code())].into());
    run_partition(&RulesJob, &facts, dir.path(), range, &code)
        .await
        .unwrap();
    let index = FindingsIndex::load(dir.path(), &Serving::current(), &[1]).unwrap();
    let f = &index.get(1, clone)[0];
    assert_eq!(f.family(), Family::Erc20Token);
    assert_eq!(
        f.evidence().len(),
        2,
        "the clone's code and the implementation's"
    );
    assert_eq!(
        f.as_of_block(),
        range.last(),
        "the implementation is read at the partition's last block"
    );

    // A code source that cannot answer fails the run instead of changing it.
    struct Down;
    #[async_trait]
    impl CodeSource for Down {
        async fn code_at(&self, _a: Address, _b: u64) -> Result<Bytes, String> {
            Err("no rpc".into())
        }
    }
    let other = tempfile::tempdir().unwrap();
    let facts2 = FactStore::open(other.path(), 1, Some(4)).unwrap();
    facts2.write_batch(&batch, "test").unwrap();
    let err = run_partition(&RulesJob, &facts2, other.path(), range, &Down)
        .await
        .unwrap_err();
    assert!(matches!(err, JobError::Code(_)), "{err}");
}
