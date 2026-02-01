//! Smoke test: consume one message from raw.erc20.<chain> to verify E2E.
//! Run with: cargo run --bin consume_raw_smoke
//! Requires KAFKA_BOOTSTRAP_SERVERS and a running producer (ingest_erc20).

use paralens::kafka::{RawErc20Event, raw_topic_erc20};
use rdkafka::Message;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{Consumer, StreamConsumer};
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    let bootstrap =
        std::env::var("KAFKA_BOOTSTRAP_SERVERS").unwrap_or_else(|_| "localhost:9092".to_owned());
    let topic = raw_topic_erc20("optimism");
    println!(
        "Consuming one message from {} (bootstrap: {})",
        topic, bootstrap
    );

    let consumer: StreamConsumer = ClientConfig::new()
        .set("bootstrap.servers", &bootstrap)
        .set("group.id", "paralens-smoke-consumer")
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "false")
        .create()?;
    consumer.subscribe([topic.as_str()].as_slice())?;

    let msg = tokio::time::timeout(Duration::from_secs(30), consumer.recv())
        .await
        .map_err(|_| anyhow::anyhow!("timeout: no message in 30s (run ingest_erc20 first)"))?
        .map_err(|e| anyhow::anyhow!("recv error: {}", e))?;

    let payload = msg
        .payload()
        .ok_or_else(|| anyhow::anyhow!("empty payload"))?;
    let event: RawErc20Event = serde_json::from_slice(payload)?;
    println!(
        "Received raw event: event_id={} tx_hash={} block={}",
        event.event_id, event.tx_hash, event.block_number
    );
    Ok(())
}
