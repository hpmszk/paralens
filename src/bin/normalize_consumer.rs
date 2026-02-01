//! Normalization consumer: reads raw.erc20.<chain>, writes actions.normalized.v1.
//! If entity is in known-address registry, emits signals.known_entity and skips behavior pipeline.
//! Run with: cargo run --bin normalize_consumer

use paralens::db::Database;
use paralens::kafka::{
    KnownEntitySignal, RawErc20Event, SIGNALS_KNOWN_ENTITY_TOPIC, ensure_topic, raw_topic_erc20,
};
use paralens::normalize::{NORMALIZED_ACTIONS_TOPIC, raw_erc20_to_normalized};
use paralens::registry::KnownAddressRegistry;
use rdkafka::Message;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{Consumer, StreamConsumer};
use rdkafka::producer::{FutureProducer, FutureRecord};
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init().unwrap();
    let bootstrap =
        std::env::var("KAFKA_BOOTSTRAP_SERVERS").unwrap_or_else(|_| "localhost:9092".to_owned());
    let chain_name =
        std::env::var("NORMALIZE_CHAIN_NAME").unwrap_or_else(|_| "optimism".to_owned());

    let topic_raw = raw_topic_erc20(&chain_name);
    println!(
        "Normalization consumer: {} -> {}",
        topic_raw, NORMALIZED_ACTIONS_TOPIC
    );

    let registry: Option<KnownAddressRegistry> = if std::env::var("DATABASE_URL").is_ok() {
        let db = Database::new(None).await?;
        let redis_url = std::env::var("REDIS_URL").ok();
        Some(KnownAddressRegistry::new(db.pool().clone(), redis_url))
    } else {
        None
    };

    let consumer: StreamConsumer = ClientConfig::new()
        .set("bootstrap.servers", &bootstrap)
        .set("group.id", "paralens-normalize-consumer")
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "true")
        .create()?;
    consumer.subscribe([topic_raw.as_str()].as_slice())?;

    let producer: FutureProducer = ClientConfig::new()
        .set("bootstrap.servers", &bootstrap)
        .set("message.timeout.ms", "5000")
        .create()?;

    ensure_topic(&bootstrap, NORMALIZED_ACTIONS_TOPIC).await?;
    ensure_topic(&bootstrap, SIGNALS_KNOWN_ENTITY_TOPIC).await?;

    loop {
        match tokio::time::timeout(Duration::from_secs(5), consumer.recv()).await {
            Ok(Ok(msg)) => {
                let payload = match msg.payload() {
                    Some(p) => p,
                    None => continue,
                };
                let raw: RawErc20Event = match serde_json::from_slice(payload) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("invalid raw event: {}", e);
                        continue;
                    }
                };
                let action = raw_erc20_to_normalized(&raw);

                if let Some(ref reg) = registry {
                    let from_known = reg
                        .is_known(raw.chain_id, &action.from)
                        .await
                        .unwrap_or(false);
                    let to_known = reg
                        .is_known(raw.chain_id, &action.to)
                        .await
                        .unwrap_or(false);
                    if from_known || to_known {
                        let entity = if from_known {
                            action.from.clone()
                        } else {
                            action.to.clone()
                        };
                        let signal = KnownEntitySignal {
                            entity: entity.clone(),
                            chain_id: raw.chain_id,
                            chain: raw.chain_name.clone(),
                            label: None,
                        };
                        let sig_payload = serde_json::to_vec(&signal)?;
                        let _ = producer
                            .send(
                                FutureRecord::to(SIGNALS_KNOWN_ENTITY_TOPIC)
                                    .payload(&sig_payload)
                                    .key(&entity),
                                Duration::from_secs(5),
                            )
                            .await;
                        println!("known_entity signal entity={}", entity);
                        continue;
                    }
                }

                let payload = serde_json::to_vec(&action)?;
                producer
                    .send(
                        FutureRecord::to(NORMALIZED_ACTIONS_TOPIC)
                            .payload(&payload)
                            .key(&action.action_id),
                        Duration::from_secs(5),
                    )
                    .await
                    .map_err(|(e, _)| anyhow::anyhow!("produce failed: {}", e))?;
                println!("normalized action_id={}", action.action_id);
            }
            Ok(Err(e)) => return Err(anyhow::anyhow!("recv error: {}", e)),
            Err(_) => {}
        }
    }
}
