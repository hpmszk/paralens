use alloy_primitives::{Address, B256, I256, U256};
use paralens_wallet::position_accounting::{
    AccountingPolicy, AccountingSubject, InventoryAccount, InventoryLot, LotReplayEngine,
    LotSelectionMethod, MarkPolicy, PgPositionStore, PositionStore, ReplayEngine, ReplayRecord,
};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires DATABASE_URL and a disposable Postgres database"]
async fn pg_position_store_round_trips_inventory_account() {
    let persistence = paralens_wallet::persistence::Persistence::from_env()
        .await
        .expect("connect")
        .expect("DATABASE_URL required");
    let subject = AccountingSubject {
        chain_id: 1,
        address: Address::from([0x11; 20]),
    };
    let asset = B256::from([0x22; 32]);
    let mut store = PgPositionStore::new(
        persistence.pool().clone(),
        "pg-position-store-test",
        subject.clone(),
    );

    let account = InventoryAccount {
        subject: subject.clone(),
        asset,
        balance: U256::from(10u64),
        open_lots: vec![InventoryLot {
            id: "test-lot".into(),
            subject: subject.address,
            asset,
            quantity_remaining: U256::from(10u64),
            acquisition_cost: None,
            acquisition_block: 1,
            acquisition_report_hash: "test-report".into(),
        }],
    };

    store
        .upsert_inventory_account(account.clone())
        .expect("upsert");
    let loaded = store
        .inventory_account(&subject, asset)
        .expect("load")
        .expect("account");
    assert_eq!(loaded, account);
}

fn priced_record(
    subject: &AccountingSubject,
    asset: B256,
    block: u64,
    signed: i64,
    value_usd: i64,
) -> ReplayRecord {
    use paralens::l2_ledger::tvfg::AssetKind;
    use paralens::l6_economic::delta::{InventoryDelta, InventoryDirection};
    use paralens::l6_economic::outcome::{
        PricedDelta, TransactionEconomicOutcome, TransactionOutcomeKind,
    };
    use paralens::l6_economic::policy::{EconomicPolicy, FixedPointAmount, PriceConfidence};

    let usd = |dollars: i64| FixedPointAmount {
        value: I256::try_from(dollars * 100_000_000).unwrap(),
        scale: 8,
    };
    let delta = InventoryDelta {
        subject: subject.address,
        node_id: 0,
        scope_id: None,
        asset,
        asset_kind: AssetKind::Erc20,
        quantity: U256::from(signed.unsigned_abs()),
        signed_quantity: I256::try_from(signed).unwrap(),
        direction: if signed >= 0 {
            InventoryDirection::Inflow
        } else {
            InventoryDirection::Outflow
        },
        edge_ids: Vec::new(),
        evidence: Vec::new(),
    };
    let priced = PricedDelta {
        inventory_delta: delta.clone(),
        quote_asset: B256::repeat_byte(0xff),
        unit_price: usd(1),
        quote_value: Some(usd(value_usd)),
        price_source_id: "test".into(),
        price_snapshot_id: "test".into(),
        price_confidence: PriceConfidence::High,
    };
    ReplayRecord {
        chain_id: subject.chain_id,
        block_number: block,
        block_hash: B256::repeat_byte(block as u8),
        tx_index: 0,
        report_hash: format!("pg-rewind-test-{block}"),
        outcome: TransactionEconomicOutcome {
            kind: TransactionOutcomeKind::ValueAndPositionDeltas,
            subject: Some(subject.address),
            inventory_deltas: vec![delta],
            position_deltas: Vec::new(),
            structural_profit: Vec::new(),
            costs: Vec::new(),
            priced_deltas: vec![priced],
            realized_pnl: Vec::new(),
            unsupported_accounting_claims: Vec::new(),
            refusals: Vec::new(),
            policy: EconomicPolicy::default(),
        },
    }
}

/// Rewind must restore the checkpointed state exactly, so that re-applying the
/// rewound blocks reproduces the pre-rewind state byte for byte.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires DATABASE_URL and a disposable Postgres database"]
async fn pg_rewind_then_replay_matches_fresh_replay() {
    let persistence = paralens_wallet::persistence::Persistence::from_env()
        .await
        .expect("connect")
        .expect("DATABASE_URL required");
    let subject = AccountingSubject {
        chain_id: 1,
        address: Address::from([0x33; 20]),
    };
    let asset = B256::from([0x44; 32]);
    let mut store = PgPositionStore::new(
        persistence.pool().clone(),
        "pg-rewind-test",
        subject.clone(),
    );
    let policy = AccountingPolicy {
        policy_id: "pg-rewind-test".into(),
        lot_selection: LotSelectionMethod::Fifo,
        mark_policy: MarkPolicy::MarkToMarket,
    };
    // Clean slate for reruns of this test against a persistent database.
    store.rewind_to_block(0).expect("reset");

    let records = vec![
        priced_record(&subject, asset, 1, 10, 10),
        priced_record(&subject, asset, 2, 10, 30),
        priced_record(&subject, asset, 3, -15, -45),
    ];

    let mut engine = LotReplayEngine::new();
    for record in &records {
        engine
            .apply_report(&mut store, &policy, record)
            .expect("apply");
        store.checkpoint(record.block_number);
    }
    let expected_account = store
        .inventory_account(&subject, asset)
        .expect("load")
        .expect("account after full replay");
    let expected_cursor = store.replay_cursor().expect("cursor").expect("some cursor");

    // Rewind past blocks 2 and 3, then re-apply them.
    let restored = store.rewind_to_block(1).expect("rewind");
    let restored = restored.expect("checkpoint at block 1");
    assert_eq!(restored.block_number, 1);
    let after_rewind = store
        .inventory_account(&subject, asset)
        .expect("load")
        .expect("account after rewind");
    assert_eq!(after_rewind.balance, U256::from(10u64));

    let mut engine2 = LotReplayEngine::new();
    for record in &records[1..] {
        engine2
            .apply_report(&mut store, &policy, record)
            .expect("reapply");
        store.checkpoint(record.block_number);
    }
    let replayed_account = store
        .inventory_account(&subject, asset)
        .expect("load")
        .expect("account after rewind+replay");
    let replayed_cursor = store.replay_cursor().expect("cursor").expect("some cursor");

    // Lot ids embed a per-engine counter and are not stable across replays;
    // the economic state (balance, quantities, costs, provenance) must be.
    assert_eq!(normalize(replayed_account), normalize(expected_account));
    assert_eq!(replayed_cursor, expected_cursor);
}

fn normalize(mut account: InventoryAccount) -> InventoryAccount {
    for lot in &mut account.open_lots {
        lot.id = String::new();
    }
    account
}
