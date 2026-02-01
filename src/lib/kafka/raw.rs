//! Raw event schema and topic names per Purpose §7.

use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::config::ClientConfig;
use serde::{Deserialize, Serialize};

/// Topic for known-entity signals (Purpose §10): emit when entity is in registry, skip deep processing.
pub const SIGNALS_KNOWN_ENTITY_TOPIC: &str = "signals.known_entity";

/// Topic name for raw ERC-20 transfer events per chain.
/// Example: `raw.erc20.optimism`.
pub fn raw_topic_erc20(chain_name: &str) -> String {
    let normalized = chain_name.to_lowercase().replace(' ', "_");
    format!("raw.erc20.{}", normalized)
}

/// Payload for signals.known_entity: entity matched the known-address registry (Purpose §10).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnownEntitySignal {
    pub entity: String,
    pub chain_id: i32,
    pub chain: String,
    pub label: Option<String>,
}

/// Raw ERC-20 transfer event as written to `raw.erc20.<chain>`.
/// Append-only; no business logic (Purpose §7).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawErc20Event {
    pub event_id: String,
    pub chain_id: i32,
    pub chain_name: String,
    pub tx_hash: String,
    pub block_number: i64,
    pub log_index: i32,
    pub from_address: Option<String>,
    pub to_address: Option<String>,
    pub amount: String,
    pub timestamp: i64,
    pub event_type: String,
    pub token_address: String,
}

/// Ensure a Kafka topic exists. Creates it with 1 partition if missing.
/// Idempotent: ignores "topic already exists" errors.
pub async fn ensure_topic(bootstrap_servers: &str, topic: &str) -> anyhow::Result<()> {
    let admin: AdminClient<DefaultClientContext> = ClientConfig::new()
        .set("bootstrap.servers", bootstrap_servers)
        .create()?;
    let new_topic = NewTopic::new(topic, 1, TopicReplication::Fixed(1));
    let result = admin
        .create_topics([new_topic].iter(), &AdminOptions::new())
        .await;
    match result {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("already exists") || msg.contains("TOPIC_ALREADY_EXISTS") {
                Ok(())
            } else {
                Err(anyhow::anyhow!("create_topic failed: {}", e))
            }
        }
    }
}
