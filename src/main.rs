// Index USDT transfers on Optimism from Jan 26, 2026
// Handles reorgs by tracking block hashes and marking blocks as canonical/non-canonical

use std::time::{self, Instant};
use std::collections::HashMap;

use arrow::{
    array::{Array, StringArray, PrimitiveArray, BinaryArray},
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
    // println!("Database connection pool created");
    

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

    // println!("Token: {:?}", token);
 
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

    // println!("Starting indexing from block {} (Jan 26, 2026)", start_block);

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
            LogField::TransactionHash, // Required to join logs with transactions
            LogField::BlockNumber,      // Required to join logs with blocks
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
        // Debug: Check what data structures are available
        // eprintln!("Response data - decoded_logs: {}, logs: {}, blocks: {}, transactions: {}", 
        //     res.data.decoded_logs.len(),
        //     res.data.logs.len(),
        //     res.data.blocks.len(),
        //     res.data.transactions.len()
        // );
        
        // Build lookup maps from block and transaction batches
        let mut block_map: HashMap<u64, (String, i64)> = HashMap::new();
        for block_batch in &res.data.blocks {
            // dbg!(block_batch.columns());
            let numbers = block_batch.column_by_name("number")
                .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
            
            let hash_col = block_batch.column_by_name("hash");
            
            let timestamps = block_batch.column_by_name("timestamp").and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
            // let schema = block_batch.schema();
            // let timestamps_col_opt = schema.column_with_name("timestamp");
            // dbg!(timestamp_bin,"timestamp_bin");
            // if timestamps_col_opt.is_none() {
            //     dbg!("No column named 'timestamp' in block batch", schema.fields().iter().map(|f| f.name()).collect::<Vec<_>>());
            // }
            // let timestamps = timestamps_col_opt
            //     .and_then(|(idx, _)| block_batch.column(idx).as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());

            // dbg!("block 'number' col", &numbers);
            // dbg!("block 'hash' col", &hash_col);
            // dbg!("block 'timestamp' col", &timestamps);
            // dbg!("try here",Some(numbers).iter().len(),Some(hash_col).iter().len(),Some(timestamps).iter().len());
            if let (Some(numbers), Some(hash_col), Some(timestamps)) = (numbers, hash_col, timestamps) {
                let hash_str = hash_col.as_any().downcast_ref::<StringArray>();
                let hash_bin = hash_col.as_any().downcast_ref::<BinaryArray>();

                for i in 0..numbers.len(){
                    if numbers.is_null(i) || timestamps.is_null(i){
                        continue;
                    }
                    let block_num = numbers.value(i);
                    // decode Binary → u64 timestamp (big‑endian Quantity)
                    // @optimize -> Should come to this later this algo is wrong, not sure
                    // fully AI written decoding
                    let ts_bytes = timestamps.value(i);
                    let mut secs:u64 = 0;
                    for b in ts_bytes {
                        secs = (secs << 8) | (*b as u64);
                    }
                    let ts = DateTime::<Utc>::from_timestamp(secs as i64, 0)
                        .unwrap_or_else(|| Utc::now());
            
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

        // Build transaction hash -> block number map from transactions batch
        // Also build transaction index -> transaction hash map for joining with logs
        // let mut tx_to_block: HashMap<String, u64> = HashMap::new();
        // let mut tx_index_to_hash: Vec<String> = Vec::new();
        // let mut tx_index_to_block: Vec<u64> = Vec::new();
        
        // for tx_batch in &res.data.transactions {
        //     let tx_hash_col = tx_batch.column_by_name("hash")
        //         .or_else(|| tx_batch.column_by_name("transaction_hash"))
        //         .or_else(|| tx_batch.column_by_name("transactionHash"));
            
        //     let tx_hashes_str = tx_hash_col
        //         .and_then(|col| col.as_any().downcast_ref::<StringArray>());
        //     let tx_hashes_bin = tx_hash_col
        //         .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
            
        //     let block_nums = tx_batch.column_by_name("block_number")
        //         .or_else(|| tx_batch.column_by_name("blockNumber"))
        //         .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
            
        //     if let (Some(block_nums), _) = (block_nums, tx_hash_col) {
        //         let hashes_str = tx_hashes_str;
        //         let hashes_bin = tx_hashes_bin;
                
        //         for i in 0..block_nums.len() {
        //             if !block_nums.is_null(i) {
        //                 let block_num = block_nums.value(i);
        //                 let tx_hash = if let Some(tx_arr) = hashes_str {
        //                     if !tx_arr.is_null(i) {
        //                         tx_arr.value(i).to_string()
        //                     } else {
        //                         continue;
        //                     }
        //                 } else if let Some(tx_arr) = hashes_bin {
        //                     if !tx_arr.is_null(i) {
        //                         format!("0x{}", hex::encode(tx_arr.value(i)))
        //                     } else {
        //                         continue;
        //                     }
        //                 } else {
        //                     continue;
        //                 };
        //                 tx_to_block.insert(tx_hash.clone(), block_num);
        //                 // Store by index for potential alignment
        //                 if i >= tx_index_to_hash.len() {
        //                     tx_index_to_hash.resize(i + 1, String::new());
        //                     tx_index_to_block.resize(i + 1, 0);
        //                 }
        //                 tx_index_to_hash[i] = tx_hash;
        //                 tx_index_to_block[i] = block_num;
        //             }
        //         }
        //     }
        // }

        // // Build a vector of block numbers from blocks batch (aligned by index)
        // let mut block_numbers_vec: Vec<u64> = Vec::new();
        // for block_batch in &res.data.blocks {
        //     let numbers = block_batch.column_by_name("number")
        //         .or_else(|| block_batch.column_by_name("block_number"))
        //         .or_else(|| block_batch.column_by_name("blockNumber"))
        //         .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());
            
        //     if let Some(nums) = numbers {
        //         for i in 0..nums.len() {
        //             if !nums.is_null(i) {
        //                 block_numbers_vec.push(nums.value(i));
        //             }
        //         }
        //     }
        // }
        
        // // Process decoded logs - they should align with logs batch by index
        // // decoded_logs contains: from, to, amount
        // // logs contains: log_index, transaction_hash (but NOT block_number - need to join with blocks)
        // let decoded_logs_batches: Vec<_> = res.data.decoded_logs.into_iter().collect();
        // let logs_batches: Vec<_> = res.data.logs.into_iter().collect();
        
        // // Process each pair of batches (decoded_logs and logs should have same length)
        // for (batch_idx, (decoded_batch, log_batch)) in decoded_logs_batches.iter().zip(logs_batches.iter()).enumerate() {
        //     // Debug: Print available columns in logs batch (only first time)
        //     if batch_idx == 0 {
        //         let log_schema = log_batch.schema();
        //         let log_column_names: Vec<String> = log_schema.fields().iter().map(|f| f.name().clone()).collect();
        //         eprintln!("Log batch columns: {:?}", log_column_names);
        //         eprintln!("Block numbers vec length: {}", block_numbers_vec.len());
        //         eprintln!("Transaction index to hash length: {}", tx_index_to_hash.len());
        //     }
            
        //     // (Optional) Check for transaction index in logs batch (currently unused)
        //     let _tx_index_col = log_batch
        //         .column_by_name("transaction_index")
        //         .or_else(|| log_batch.column_by_name("transactionIndex"))
        //         .or_else(|| log_batch.column_by_name("tx_index"))
        //         .or_else(|| log_batch.column_by_name("txIndex"));
        //     // Get arrays from decoded_logs batch - try both StringArray and BinaryArray for addresses
        //     let from_array_str = decoded_batch
        //         .column_by_name("from")
        //         .and_then(|col| col.as_any().downcast_ref::<StringArray>());
        //     let from_array_bin = decoded_batch
        //         .column_by_name("from")
        //         .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
            
        //     let to_array_str = decoded_batch
        //         .column_by_name("to")
        //         .and_then(|col| col.as_any().downcast_ref::<StringArray>());
        //     let to_array_bin = decoded_batch
        //         .column_by_name("to")
        //         .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());
            
        //     let amount_array = decoded_batch
        //         .column_by_name("amount")
        //         .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());

        //     // Get log_index, transaction_hash, and block_number from logs batch
        //     // These fields are now available because we selected them in the query
        //     let log_indices = log_batch
        //         .column_by_name("log_index")
        //         .or_else(|| log_batch.column_by_name("logIndex"))
        //         .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());

        //     let block_numbers = log_batch
        //         .column_by_name("block_number")
        //         .or_else(|| log_batch.column_by_name("blockNumber"))
        //         .and_then(|col| col.as_any().downcast_ref::<PrimitiveArray<UInt64Type>>());

        //     let tx_hash_col = log_batch
        //         .column_by_name("transaction_hash")
        //         .or_else(|| log_batch.column_by_name("transactionHash"));
            
        //     let tx_hashes_str = tx_hash_col
        //         .and_then(|col| col.as_any().downcast_ref::<StringArray>());
        //     let tx_hashes_bin = tx_hash_col
        //         .and_then(|col| col.as_any().downcast_ref::<BinaryArray>());

        //     if amount_array.is_none() || log_indices.is_none() || block_numbers.is_none() {
        //         eprintln!("Warning: Missing required columns in batch. amount: {:?}, log_index: {:?}, block_number: {:?}", 
        //             amount_array.is_some(), log_indices.is_some(), block_numbers.is_some());
        //         continue;
        //     }

        //     let amount_array = amount_array.unwrap();
        //     let log_indices = log_indices.unwrap();
        //     let block_numbers = block_numbers.unwrap();
            
        //     // Process each event
        //     for i in 0..amount_array.len() {
        //         if amount_array.is_null(i) || log_indices.is_null(i) || block_numbers.is_null(i) {
        //             continue;
        //         }

        //         let log_index = log_indices.value(i) as i32;
        //         let amount_raw = amount_array.value(i);
        //         let block_number = block_numbers.value(i) as i64;
                
        //         // Get transaction hash from logs batch (now available because we selected LogField::TransactionHash)
        //         let tx_hash = if let Some(tx_arr) = &tx_hashes_str {
        //             if !tx_arr.is_null(i) {
        //                 tx_arr.value(i).to_string()
        //             } else {
        //                 eprintln!("Warning: Transaction hash is null for log index {}, skipping", i);
        //                 continue;
        //             }
        //         } else if let Some(tx_arr) = &tx_hashes_bin {
        //             if !tx_arr.is_null(i) {
        //                 format!("0x{}", hex::encode(tx_arr.value(i)))
        //             } else {
        //                 eprintln!("Warning: Transaction hash is null for log index {}, skipping", i);
        //                 continue;
        //             }
        //         } else {
        //             eprintln!("Warning: Could not extract transaction hash for log index {}, skipping", i);
        //             continue;
        //         };
        //         // dbg!("block_map====> ",&block_map);
        //         // Get block data from block_map or database
        //         let (block_hash, timestamp) = if let Some((hash, ts)) = block_map.get(&(block_number as u64)) {
        //             (hash.clone(), DateTime::<Utc>::from_timestamp(*ts, 0).unwrap_or_else(|| Utc::now()))
        //         } else {
        //             // Fallback: try to get block from database (note: blocks table `chain_id` references `chains.id`)
        //             match BlockRepository::get_by_block_number(pool, chain.id, block_number).await? {
        //                 Some(b) => (b.block_hash.clone(), b.timestamp),
        //                 None => {
        //                     eprintln!(
        //                         "Warning: Block {} (chain row id {}, evm chain_id {}) not found and no block data in response",
        //                         block_number, chain.id, chain.chain_id
        //                     );
        //                     (format!("0x{:064x}", block_number), Utc::now())
        //                 }
        //             }
        //         };

        //         // Insert or update block (this handles reorg detection internally)
        //         let block = BlockRepository::insert_or_get(
        //             pool,
        //             chain.id,
        //             block_number,
        //             &block_hash,
        //             timestamp,
        //         )
        //         .await?;

        //         // Only process events from canonical blocks
        //         if !block.canonical {
        //             continue;
        //         }

        //         block_hash_cache.insert(block_number as u64, block_hash.clone());
                
        //         // Extract addresses from "from" and "to" columns - try StringArray first, then BinaryArray
        //         let from_addr = if let Some(from_arr) = &from_array_str {
        //             if !from_arr.is_null(i) {
        //                 let from_hex = from_arr.value(i);
        //                 let hex_clean = from_hex.strip_prefix("0x").unwrap_or(from_hex);
        //                 let addr_hex = if hex_clean.len() >= 40 {
        //                     &hex_clean[hex_clean.len() - 40..]
        //                 } else {
        //                     hex_clean
        //                 };
        //                 Some(format!("0x{}", addr_hex.to_lowercase()))
        //             } else {
        //                 None
        //             }
        //         } else if let Some(from_arr) = &from_array_bin {
        //             if !from_arr.is_null(i) {
        //                 let from_bytes = from_arr.value(i);
        //                 // Take last 20 bytes (address length)
        //                 let addr_bytes = if from_bytes.len() >= 20 {
        //                     &from_bytes[from_bytes.len() - 20..]
        //                 } else {
        //                     from_bytes
        //                 };
        //                 Some(format!("0x{}", hex::encode(addr_bytes)))
        //             } else {
        //                 None
        //             }
        //         } else {
        //             None
        //         };

        //         let to_addr = if let Some(to_arr) = &to_array_str {
        //             if !to_arr.is_null(i) {
        //                 let to_hex = to_arr.value(i);
        //                 let hex_clean = to_hex.strip_prefix("0x").unwrap_or(to_hex);
        //                 let addr_hex = if hex_clean.len() >= 40 {
        //                     &hex_clean[hex_clean.len() - 40..]
        //                 } else {
        //                     hex_clean
        //                 };
        //                 Some(format!("0x{}", addr_hex.to_lowercase()))
        //             } else {
        //                 None
        //             }
        //         } else if let Some(to_arr) = &to_array_bin {
        //             if !to_arr.is_null(i) {
        //                 let to_bytes = to_arr.value(i);
        //                 // Take last 20 bytes (address length)
        //                 let addr_bytes = if to_bytes.len() >= 20 {
        //                     &to_bytes[to_bytes.len() - 20..]
        //                 } else {
        //                     to_bytes
        //                 };
        //                 Some(format!("0x{}", hex::encode(addr_bytes)))
        //             } else {
        //                 None
        //             }
        //         } else {
        //             None
        //         };

        //         // Determine event type: mint (from is zero), burn (to is zero), transfer (both non-zero)
        //         let zero_address = "0x0000000000000000000000000000000000000000";
        //         let event_type = match (&from_addr, &to_addr) {
        //             (Some(from), _) if from.to_lowercase() == zero_address => "mint",
        //             (_, Some(to)) if to.to_lowercase() == zero_address => "burn",
        //             _ => "transfer",
        //         };

        //         match event_type {
        //             "mint" => num_mints += 1,
        //             "burn" => num_burns += 1,
        //             _ => num_transfers += 1,
        //         }

        //         // Convert amount to Decimal (USDT has 6 decimals)
        //         let amount = Decimal::from(amount_raw);

        //         // Insert token event
        //         TokenEventRepository::insert(
        //             pool,
        //             block.id,
        //             token.id,
        //             &tx_hash,
        //             log_index,
        //             from_addr.as_deref(),
        //             to_addr.as_deref(),
        //             amount,
        //             block.timestamp,
        //             event_type,
        //         )
        //         .await?;

        //         num_events += 1;
        //     }
       
        // }

        // let elapsed = start.elapsed().as_secs();
        // let events_per_sec = if elapsed > 0 {
        //     num_events / elapsed
        // } else {
        //     0
        // };

        // println!(
        //     "Scanned up to block: {}, Total events: {} (transfers: {}, mints: {}, burns: {}), Events/sec: {}",
        //     res.next_block,
        //     num_events,
        //     num_transfers,
        //     num_mints,
        //     num_burns,
        //     events_per_sec
        // );
        dbg!(block_map);
    }

    println!(
        "Indexing complete! Processed {} events in {:.2} seconds",
        num_events,
        start.elapsed().as_secs_f64()
    );

    Ok(())
}