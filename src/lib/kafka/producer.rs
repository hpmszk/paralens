//! Producer for raw ERC-20 events to Kafka.

use crate::kafka::raw::{RawErc20Event, ensure_topic, raw_topic_erc20};
use rdkafka::config::ClientConfig;
use rdkafka::producer::{FutureProducer, FutureRecord};
use std::time::Duration;

/// Producer for raw.erc20.* topics. If Kafka is not configured, sending is a no-op.
pub struct RawProducer {
    inner: Option<FutureProducer>,
    bootstrap_servers: String,
}

impl RawProducer {
    /// Create a producer. If `bootstrap_servers` is empty, all sends are no-ops.
    pub fn new(bootstrap_servers: String) -> anyhow::Result<Self> {
        let inner = if bootstrap_servers.is_empty() {
            None
        } else {
            let producer: FutureProducer = ClientConfig::new()
                .set("bootstrap.servers", &bootstrap_servers)
                .set("message.timeout.ms", "5000")
                .create()?;
            Some(producer)
        };
        Ok(Self {
            inner,
            bootstrap_servers,
        })
    }

    /// Ensure the raw.erc20.<chain> topic exists, then send the event.
    pub async fn send_raw_erc20(
        &self,
        chain_name: &str,
        event: &RawErc20Event,
    ) -> anyhow::Result<()> {
        let Some(ref producer) = self.inner else {
            return Ok(());
        };
        let topic = raw_topic_erc20(chain_name);
        ensure_topic(&self.bootstrap_servers, &topic).await?;
        let payload = serde_json::to_vec(event)?;
        producer
            .send(
                FutureRecord::to(topic.as_str())
                    .payload(&payload)
                    .key(&event.event_id),
                Duration::from_secs(5),
            )
            .await
            .map_err(|(e, _)| anyhow::anyhow!("Kafka send failed: {}", e))?;
        Ok(())
    }
}
