//! ERC-20 transfer ingestion from HyperSync into PostgreSQL (and later Kafka).
//! Used by the default binary and by `ingest_erc20`.

use std::collections::HashMap;
use std::time::Duration;

use arrow::{
    array::{Array, BinaryArray, PrimitiveArray, StringArray},
    datatypes::UInt64Type,
};
use chrono::{DateTime, Utc};
use hypersync_client::{
    Client, ColumnMapping, DataType, SerializationFormat, StreamConfig,
    net_types::{BlockField, LogField, LogFilter, Query, TransactionField},
};
use rust_decimal::Decimal;
use tokio::time::sleep;

use crate::db::Database;
use crate::kafka::{KafkaConfig, RawErc20Event, RawProducer};
use crate::repositories::{
    BlockRepository, ChainRepository, LastProcessedBlockRepository, TokenEventRepository,
    TokenRepository,
};

/// Run the ERC-20 ingestion loop: index USDT transfers on Optimism via HyperSync into PostgreSQL.
pub async fn run() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init().unwrap();
    let db = Database::new(None).await?;
    let pool = db.pool();

    let kafka_config = KafkaConfig::from_env();
    let raw_producer = RawProducer::new(if kafka_config.enabled() {
        kafka_config.bootstrap_servers.clone()
    } else {
        String::new()
    })?;

    let chain = ChainRepository::get_or_create(pool, 10i32, "Optimism").await?;

    let token = TokenRepository::get_or_create(
        pool,
        chain.id,
        "0x94b008aa00579c1307b0ef2c499ad98a8ce58e58",
        Some("USDT"),
        Some(6i32),
        Some("Tether USD"),
    )
    .await?;

    let client = Client::builder()
        .chain_id(10)
        .api_token(std::env::var("ENVIO_API_TOKEN")?)
        .serialization_format(SerializationFormat::CapnProto {
            should_cache_queries: true,
        })
        .build()
        .unwrap();

    let last_processed_block =
        LastProcessedBlockRepository::get_last_processed_block(pool, chain.id, token.id).await?;

    let mut current_block = last_processed_block
        .map(|info| info.block_number as u64)
        .unwrap();

    println!("Starting indexing from block {}", current_block);

    let mut num_events = 0u64;
    let mut num_transfers = 0u64;
    let mut num_mints = 0u64;
    let mut num_burns = 0u64;
    let start = std::time::Instant::now();

    let mut block_hash_cache: HashMap<u64, String> = HashMap::new();
    let mut last_processed_block_ts: DateTime<Utc> = DateTime::<Utc>::from_timestamp(0, 0).unwrap();

    loop {
        println!("Querying from block {}", current_block);

        let query = Query::new()
            .from_block(current_block)
            .where_logs(
                LogFilter::all()
                    .and_address(["0x94b008aa00579c1307b0ef2c499ad98a8ce58e58"])?
                    .and_topic0([
                        "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
                    ])?,
            )
            .select_block_fields([BlockField::Number, BlockField::Hash, BlockField::Timestamp])
            .select_transaction_fields([TransactionField::Hash, TransactionField::BlockNumber])
            .select_log_fields([
                LogField::Data,
                LogField::Topic0,
                LogField::Topic1,
                LogField::Topic2,
                LogField::Topic3,
                LogField::LogIndex,
                LogField::TransactionHash,
                LogField::BlockNumber,
            ]);

        let mut receiver = client
            .stream_arrow(
                query,
                StreamConfig {
                    event_signature: Some(
                        "Transfer(address indexed from, address indexed to, uint256 amount)"
                            .to_owned(),
                    ),
                    column_mapping: Some(ColumnMapping {
                        decoded_log: [("amount".to_owned(), DataType::UInt64)]
                            .into_iter()
                            .collect(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap();

        while let Some(res) = receiver.recv().await {
            let res = res.unwrap();

            let mut block_map: HashMap<u64, (String, i64)> = HashMap::new();
            for block_batch in &res.data.blocks {
                let numbers = block_batch
                    .column_by_name("number")
                    .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
                let hash_col = block_batch.column_by_name("hash");
                let timestamps = block_batch
                    .column_by_name("timestamp")
                    .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
                if let (Some(numbers), Some(hash_col), Some(timestamps)) =
                    (numbers, hash_col, timestamps)
                {
                    let hash_str = hash_col.as_any().downcast_ref::<StringArray>();
                    let hash_bin = hash_col.as_any().downcast_ref::<BinaryArray>();
                    for i in 0..numbers.len() {
                        if numbers.is_null(i) || timestamps.is_null(i) {
                            continue;
                        }
                        let block_num = numbers.value(i);
                        let ts_bytes = timestamps.value(i);
                        let mut secs: u64 = 0;
                        for b in ts_bytes {
                            secs = (secs << 8) | (*b as u64);
                        }
                        let ts = DateTime::<Utc>::from_timestamp(secs as i64, 0)
                            .unwrap_or_else(Utc::now);
                        let hash = if let Some(h_arr) = hash_str {
                            if h_arr.is_null(i) {
                                continue;
                            }
                            h_arr.value(i).to_string()
                        } else if let Some(h_arr) = hash_bin {
                            if h_arr.is_null(i) {
                                continue;
                            }
                            format!("0x{}", hex::encode(h_arr.value(i)))
                        } else {
                            continue;
                        };
                        block_map.insert(block_num, (hash, ts.timestamp()));
                    }
                }
            }

            let mut tx_to_block: HashMap<String, u64> = HashMap::new();
            let mut tx_index_to_hash: Vec<String> = Vec::new();
            let mut tx_index_to_block: Vec<u64> = Vec::new();

            for tx_batch in &res.data.transactions {
                let tx_hash_col = tx_batch.column_by_name("hash");
                let tx_hashes_str =
                    tx_hash_col.and_then(|col| col.as_any().downcast_ref::<StringArray>());
                let tx_hashes_bin =
                    tx_hash_col.and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
                let block_nums = tx_batch
                    .column_by_name("block_number")
                    .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
                if let (Some(block_nums), _) = (block_nums, tx_hash_col) {
                    for i in 0..block_nums.len() {
                        if !block_nums.is_null(i) {
                            let block_num = block_nums.value(i);
                            let tx_hash = if let Some(tx_arr) = tx_hashes_str {
                                if !tx_arr.is_null(i) {
                                    tx_arr.value(i).to_string()
                                } else {
                                    continue;
                                }
                            } else if let Some(tx_arr) = tx_hashes_bin {
                                if !tx_arr.is_null(i) {
                                    format!("0x{}", hex::encode(tx_arr.value(i)))
                                } else {
                                    continue;
                                }
                            } else {
                                continue;
                            };
                            tx_to_block.insert(tx_hash.clone(), block_num);
                            if i >= tx_index_to_hash.len() {
                                tx_index_to_hash.resize(i + 1, String::new());
                                tx_index_to_block.resize(i + 1, 0);
                            }
                            tx_index_to_hash[i] = tx_hash;
                            tx_index_to_block[i] = block_num;
                        }
                    }
                }
            }

            let decoded_logs_batches: Vec<_> = res.data.decoded_logs.into_iter().collect();
            let logs_batches: Vec<_> = res.data.logs.into_iter().collect();

            for (_batch_idx, (decoded_batch, log_batch)) in decoded_logs_batches
                .iter()
                .zip(logs_batches.iter())
                .enumerate()
            {
                let from_array_bin = decoded_batch
                    .column_by_name("from")
                    .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
                let to_array_bin = decoded_batch
                    .column_by_name("to")
                    .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
                let amount_array = decoded_batch
                    .column_by_name("amount")
                    .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
                let log_indices = log_batch
                    .column_by_name("log_index")
                    .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
                let block_numbers = log_batch
                    .column_by_name("block_number")
                    .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
                let tx_hash_col = log_batch.column_by_name("transaction_hash");
                let tx_hashes_str =
                    tx_hash_col.and_then(|col| col.as_any().downcast_ref::<StringArray>());
                let tx_hashes_bin =
                    tx_hash_col.and_then(|col| col.as_any().downcast_ref::<BinaryArray>());

                if amount_array.is_none() || log_indices.is_none() || block_numbers.is_none() {
                    continue;
                }
                let amount_array = amount_array.unwrap();
                let log_indices = log_indices.unwrap();
                let block_numbers = block_numbers.unwrap();

                for i in 0..amount_array.len() {
                    if amount_array.is_null(i) || log_indices.is_null(i) || block_numbers.is_null(i)
                    {
                        continue;
                    }
                    let log_index = log_indices.value(i) as i32;
                    let amount_raw = amount_array.value(i);
                    let block_number = block_numbers.value(i) as i64;

                    let tx_hash = if let Some(tx_arr) = &tx_hashes_str {
                        if !tx_arr.is_null(i) {
                            tx_arr.value(i).to_string()
                        } else {
                            continue;
                        }
                    } else if let Some(tx_arr) = &tx_hashes_bin {
                        if !tx_arr.is_null(i) {
                            format!("0x{}", hex::encode(tx_arr.value(i)))
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    };

                    let (block_hash, timestamp) = if let Some((hash, ts)) =
                        block_map.get(&(block_number as u64))
                    {
                        let ts = DateTime::<Utc>::from_timestamp(*ts, 0).unwrap_or_else(Utc::now);
                        (hash.clone(), ts)
                    } else {
                        match BlockRepository::get_by_block_number(pool, chain.id, block_number)
                            .await?
                        {
                            Some(b) => (b.block_hash.clone(), b.timestamp),
                            None => (format!("0x{:064x}", block_number), Utc::now()),
                        }
                    };

                    let block = BlockRepository::insert_or_get(
                        pool,
                        chain.id,
                        block_number,
                        &block_hash,
                        timestamp,
                    )
                    .await?;

                    if !block.canonical {
                        continue;
                    }
                    block_hash_cache.insert(block_number as u64, block_hash.clone());

                    let from_addr = if let Some(from_arr) = &from_array_bin {
                        if !from_arr.is_null(i) {
                            let from_bytes = from_arr.value(i);
                            let addr_bytes = if from_bytes.len() >= 20 {
                                &from_bytes[from_bytes.len() - 20..]
                            } else {
                                from_bytes
                            };
                            Some(format!("0x{}", hex::encode(addr_bytes)))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let to_addr = if let Some(to_arr) = &to_array_bin {
                        if !to_arr.is_null(i) {
                            let to_bytes = to_arr.value(i);
                            let addr_bytes = if to_bytes.len() >= 20 {
                                &to_bytes[to_bytes.len() - 20..]
                            } else {
                                to_bytes
                            };
                            Some(format!("0x{}", hex::encode(addr_bytes)))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let zero_address = "0x0000000000000000000000000000000000000000";
                    let event_type = match (&from_addr, &to_addr) {
                        (Some(from), _) if from.to_lowercase() == zero_address => "mint",
                        (_, Some(to)) if to.to_lowercase() == zero_address => "burn",
                        _ => "transfer",
                    };
                    match event_type {
                        "mint" => num_mints += 1,
                        "burn" => num_burns += 1,
                        _ => num_transfers += 1,
                    }

                    let amount = Decimal::from(amount_raw);
                    TokenEventRepository::insert(
                        pool,
                        block.id,
                        token.id,
                        &tx_hash,
                        log_index,
                        from_addr.as_deref(),
                        to_addr.as_deref(),
                        amount,
                        block.timestamp,
                        event_type,
                    )
                    .await?;

                    let raw_event = RawErc20Event {
                        event_id: uuid::Uuid::new_v4().to_string(),
                        chain_id: chain.chain_id,
                        chain_name: chain.name.clone(),
                        tx_hash: tx_hash.clone(),
                        block_number,
                        log_index,
                        from_address: from_addr.clone(),
                        to_address: to_addr.clone(),
                        amount: amount.to_string(),
                        timestamp: block.timestamp.timestamp(),
                        event_type: event_type.to_owned(),
                        token_address: token.token_address.clone(),
                    };
                    let _ = raw_producer.send_raw_erc20(&chain.name, &raw_event).await;

                    num_events += 1;
                    last_processed_block_ts = block.timestamp;
                }
            }

            let elapsed = start.elapsed().as_secs();
            let events_per_sec = if elapsed > 0 { num_events / elapsed } else { 0 };
            println!(
                "Scanned up to block: {}, Total events: {} (transfers: {}, mints: {}, burns: {}), Events/sec: {}",
                res.next_block, num_events, num_transfers, num_mints, num_burns, events_per_sec
            );
            LastProcessedBlockRepository::upsert_last_processed_block(
                pool,
                chain.id,
                token.id,
                res.next_block as i64,
                last_processed_block_ts,
            )
            .await?;
            current_block = res.next_block;
        }

        println!(
            "Stream ended at block {}. Sleeping 3 seconds before re-querying for new blocks...",
            current_block
        );
        sleep(Duration::from_secs(3)).await;
    }
}
