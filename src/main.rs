// Index USDT transfers on Optimism from Jan 26, 2026
// Handles reorgs by tracking block hashes and marking blocks as canonical/non-canonical

use std::time::Instant;
use std::collections::HashMap;

use arrow::{
    array::{Array, AsArray},
    datatypes::{UInt64Type},
};
use hypersync_client::{
    net_types::{BlockField, LogField, LogFilter, Query, TransactionField},
    Client, ColumnMapping, DataType, SerializationFormat, StreamConfig,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use hex;

use envio_rs::db::Database;
use envio_rs::repositories::{
    ChainRepository, TokenRepository, BlockRepository, TokenEventRepository,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Load environment variables from .env file
    dotenv::dotenv().ok();
    
    env_logger::init().unwrap();
    
    // Initialize database connection using the library
    let db = Database::new(None).await?;
    println!("Database connection pool created");
    

    // Get the pool for use throughout the application
    let pool = db.pool();
    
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

    println!("Token: {:?}", token);
 
    let client = Client::builder()
        .chain_id(10)
        .api_token(std::env::var("ENVIO_API_TOKEN")?)
        .serialization_format(SerializationFormat::CapnProto {
            should_cache_queries: true,
        })
        .build()
        .unwrap();

    // Starting block for Jan 26, 2026 on Optimism
    // This should be set to the correct block number for that date
    let start_block = 10123123;

    println!("Starting indexing from block {} (Jan 26, 2026)", start_block);

    let query = Query::new()
        .from_block(start_block)
        // Filter for USDT Transfer events
        .where_logs(
            LogFilter::all()
                .and_address(["0x94b008aa00579c1307b0ef2c499ad98a8ce58e58"])?
                .and_topic0([
                    "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef", // Transfer event
                ])?,
        )
        // Select block fields for reorg detection
        .select_block_fields([
            BlockField::Number,
            BlockField::Hash,
            BlockField::Timestamp,
        ])
        // Select transaction fields
        .select_transaction_fields([
            TransactionField::Hash,
        ])
        // Select log fields
        .select_log_fields([
            LogField::Data,
            LogField::Topic0,
            LogField::Topic1, // from address
            LogField::Topic2, // to address
            LogField::Topic3,
            LogField::LogIndex,
        ]);

    println!("Starting the stream");

    // Stream arrow data with proper decoding
    let mut receiver = client
        .stream_arrow(
            query,
            StreamConfig {
                // Pass the event signature for decoding
                event_signature: Some(
                    "Transfer(address indexed from, address indexed to, uint256 amount)".to_owned(),
                ),
                column_mapping: Some(ColumnMapping {
                    decoded_log: [
                        ("amount".to_owned(), DataType::UInt64),
                    ]
                    .into_iter()
                    .collect(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let mut num_events = 0;
    let mut num_transfers = 0;
    let mut num_mints = 0;
    let mut num_burns = 0;
    let start = Instant::now();

    // Track the last processed block for reorg detection
    let mut block_hash_cache: HashMap<u64, String> = HashMap::new();
    // dbg!("its here 0");
    // Receive the data in a loop
    while let Some(res) = receiver.recv().await {
        // dbg!("response",&res);
        let res = res.unwrap();
        // dbg!("its here 1",res.data.decoded_logs.len());
        // Process decoded logs (blocks and transactions are automatically joined)
        for batch in res.data.decoded_logs {
            // Get arrays from the batch
            let from_array = batch
                .column_by_name("from")
                .and_then(|col| col.as_string::<i32>().ok());
            let to_array = batch
                .column_by_name("to")
                .and_then(|col| col.as_string::<i32>().ok());
            let amount_array = batch
                .column_by_name("amount")
                .and_then(|col| col.as_primitive::<UInt64Type>().ok());

            // Get block and transaction data (joined automatically by HyperSync)
            // Try different possible column names for block data
            let block_numbers = batch
                .column_by_name("block_number")
                .or_else(|| batch.column_by_name("blockNumber"))
                .and_then(|col| col.as_primitive::<UInt64Type>().ok());
            let block_hashes = batch
                .column_by_name("block_hash")
                .or_else(|| batch.column_by_name("blockHash"))
                .and_then(|col| col.as_string::<i32>().ok());
            let block_timestamps = batch
                .column_by_name("block_timestamp")
                .or_else(|| batch.column_by_name("blockTimestamp"))
                .or_else(|| batch.column_by_name("timestamp"))
                .and_then(|col| col.as_primitive::<UInt64Type>().ok());
            let tx_hashes = batch
                .column_by_name("transaction_hash")
                .or_else(|| batch.column_by_name("transactionHash"))
                .and_then(|col| col.as_string::<i32>().ok());
            let log_indices = batch
                .column_by_name("log_index")
                .or_else(|| batch.column_by_name("logIndex"))
                .and_then(|col| col.as_primitive::<UInt64Type>().ok());
            dbg!("its here 3");
            if from_array.is_none()
                || to_array.is_none()
                || amount_array.is_none()
                || block_numbers.is_none()
                || tx_hashes.is_none()
                || log_indices.is_none()
            {
                eprintln!("Warning: Missing required columns in batch, skipping");
                continue;
            }
            dbg!("its here 4");
            let from_array = from_array.unwrap();
            let to_array = to_array.unwrap();
            let amount_array = amount_array.unwrap();
            let block_numbers = block_numbers.unwrap();
            let tx_hashes = tx_hashes.unwrap();
            let log_indices = log_indices.unwrap();
            // dbg!(from_array);
            // Process each event
            for i in 0..amount_array.len() {
                if amount_array.is_null(i)
                    || block_numbers.is_null(i)
                    || tx_hashes.is_null(i)
                    || log_indices.is_null(i)
                {
                    continue;
                }

                let block_number = block_numbers.value(i) as i64;
                let tx_hash = format!("0x{}", hex::encode(tx_hashes.value(i)));
                let log_index = log_indices.value(i) as i32;
                let amount_raw = amount_array.value(i);
                // dbg!(&tx_hash);
                // Get or create block - handle block hash and timestamp
                let (block_hash, timestamp) = if let (Some(hashes), Some(timestamps)) = (&block_hashes, &block_timestamps) {
                    if !hashes.is_null(i) && !timestamps.is_null(i) {
                        let hash_raw = hashes.value(i);
                        let hash = format!("0x{}", hex::encode(hash_raw));
                        let ts = DateTime::<Utc>::from_timestamp(
                            timestamps.value(i) as i64,
                            0,
                        )
                        .unwrap_or_else(|| Utc::now());
                        (hash, ts)
                    } 
                    else {
                        // Fallback: try to get block from database
                        match BlockRepository::get_by_block_number(pool, chain.id, block_number).await? {
                            Some(b) => (b.block_hash.clone(), b.timestamp),
                            // (b.await?.block_hash.clone(), b.timestamp),
                            None => {
                                // Last resort: use current time and placeholder hash
                                // This should rarely happen if HyperSync is working correctly
                                eprintln!("Warning: Block {} not found and no block data in response", block_number);
                                (format!("0x{:064x}", block_number), Utc::now())
                            }
                        }
                    }
                } else {
                    // Block data not in response, try database
                    match BlockRepository::get_by_block_number(pool, chain.id, block_number).await? {
                        Some(b) => (b.block_hash.clone(), b.timestamp),
                        None => {
                            eprintln!("Warning: Block {} not found and no block data in response", block_number);
                            (format!("0x{:064x}", block_number), Utc::now())
                        }
                    }
                };
                
                // // Check for reorg: if we've seen this block number before with a different hash
                // if let Some(cached_hash) = block_hash_cache.get(&(block_number as u64)) {
                //     if cached_hash != &block_hash {
                //         println!(
                //             "Reorg detected at block {}: hash changed from {} to {}",
                //             block_number, cached_hash, block_hash
                //         );
                //     }
                // }

                // Insert or update block (this handles reorg detection internally)
                let block = BlockRepository::insert_or_get(
                    pool,
                    chain.id,
                    block_number,
                    &block_hash,
                    timestamp,
                )
                .await?;

                // Only process events from canonical blocks
                if !block.canonical {
                    continue;
                }

                block_hash_cache.insert(block_number as u64, block_hash);
                
                // Decode addresses from topics (topics are 32 bytes, addresses are last 20 bytes)
                // The decoded_log should have "from" and "to" as strings already, but if not, decode from topics
                let from_addr = if !from_array.is_null(i) {
                    let from_hex = from_array.value(i);
                    // Remove 0x prefix if present, then take last 40 chars (20 bytes = 40 hex chars)
                    let hex_clean = from_hex.strip_prefix("0x").unwrap_or(from_hex);
                    let addr_hex = if hex_clean.len() >= 40 {
                        &hex_clean[hex_clean.len() - 40..]
                    } else {
                        hex_clean
                    };
                    Some(format!("0x{}", addr_hex.to_lowercase()))
                } else {
                    None
                };

                let to_addr = if !to_array.is_null(i) {
                    let to_hex = to_array.value(i);
                    let hex_clean = to_hex.strip_prefix("0x").unwrap_or(to_hex);
                    let addr_hex = if hex_clean.len() >= 40 {
                        &hex_clean[hex_clean.len() - 40..]
                    } else {
                        hex_clean
                    };
                    Some(format!("0x{}", addr_hex.to_lowercase()))
                } else {
                    None
                };

                // Determine event type: mint (from is zero), burn (to is zero), transfer (both non-zero)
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

                // Convert amount to Decimal (USDT has 6 decimals)
                let amount = Decimal::from(amount_raw);

                // Insert token event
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

                num_events += 1;
            }
       
        }

        let elapsed = start.elapsed().as_secs();
        let events_per_sec = if elapsed > 0 {
            num_events / elapsed
        } else {
            0
        };

        println!(
            "Scanned up to block: {}, Total events: {} (transfers: {}, mints: {}, burns: {}), Events/sec: {}",
            res.next_block,
            num_events,
            num_transfers,
            num_mints,
            num_burns,
            events_per_sec
        );
    }

    println!(
        "Indexing complete! Processed {} events in {:.2} seconds",
        num_events,
        start.elapsed().as_secs_f64()
    );

    Ok(())
}