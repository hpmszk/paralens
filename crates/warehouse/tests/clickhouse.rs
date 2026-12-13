//! Against a real ClickHouse. Ignored by default (tests run offline); CI runs
//! it with a ClickHouse service container:
//!
//! ```text
//! CLICKHOUSE_URL=http://localhost:8123 cargo test -p paralens-warehouse -- --ignored
//! ```

use alloy_primitives::{Address, B256, U256};
use paralens_facts::{Block, BlockRange, Coverage, FactBatch, FactStore, Table};
use paralens_warehouse::{tables, ClickHouse, WarehouseError};

fn blocks(range: BlockRange, salt: u64) -> FactBatch {
    let mut b = FactBatch::new(range, &[Table::Blocks], Coverage::default());
    for n in range.start..range.end {
        b.blocks.push(Block {
            block_number: n,
            block_hash: B256::from(U256::from(n * 10 + salt + 1)),
            parent_hash: if n == range.start {
                B256::ZERO
            } else {
                B256::from(U256::from((n - 1) * 10 + salt + 1))
            },
            timestamp: n,
            miner: Address::ZERO,
            gas_used: 1,
            gas_limit: 2,
            base_fee_per_gas: Some(U256::MAX),
            tx_count: 0,
        });
    }
    b
}

#[tokio::test]
#[ignore = "needs CLICKHOUSE_URL"]
async fn loads_once_and_refuses_changed_content() {
    let url = std::env::var("CLICKHOUSE_URL").expect("set CLICKHOUSE_URL");
    let db = format!("paralens_test_{}", std::process::id());
    let ch = ClickHouse::new(
        &url,
        &db,
        std::env::var("CLICKHOUSE_USER").ok(),
        std::env::var("CLICKHOUSE_PASSWORD").ok(),
    );
    ch.migrate(1).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = FactStore::open(dir.path(), 1, Some(4)).unwrap();
    let part = BlockRange::new(0, 4);
    store.write_batch(&blocks(part, 0), "test").unwrap();
    let spec = tables().into_iter().find(|t| t.name == "blocks").unwrap();
    let manifest = store.dataset().manifest("blocks", part).unwrap().unwrap();
    let bytes = std::fs::read(store.dataset().parquet_path("blocks", part)).unwrap();

    assert!(ch
        .load_partition(&spec, &manifest, bytes.clone())
        .await
        .unwrap());
    assert!(
        !ch.load_partition(&spec, &manifest, bytes.clone())
            .await
            .unwrap(),
        "second load is a no-op"
    );
    let count = ch
        .query(&format!(
            "SELECT count() FROM `{db}`.`blocks_1` FORMAT TabSeparated"
        ))
        .await
        .unwrap();
    assert_eq!(count.trim(), "4");
    // The 256-bit view reads the decimal strings losslessly.
    let max = ch
        .query(&format!("SELECT toString(max(base_fee_per_gas_u256)) FROM `{db}`.`blocks_1_v` FORMAT TabSeparated"))
        .await
        .unwrap();
    assert_eq!(max.trim(), U256::MAX.to_string());

    let mut changed = manifest.clone();
    changed.content_id = "blake3:different".into();
    let err = ch.load_partition(&spec, &changed, bytes).await.unwrap_err();
    assert!(matches!(err, WarehouseError::Conflict { .. }), "{err}");

    ch.execute(&format!("DROP DATABASE `{db}`")).await.unwrap();
}
