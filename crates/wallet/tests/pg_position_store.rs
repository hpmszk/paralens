use alloy_primitives::{Address, B256, U256};
use paralens_wallet::position_accounting::{
    AccountingSubject, InventoryAccount, InventoryLot, PgPositionStore, PositionStore,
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
