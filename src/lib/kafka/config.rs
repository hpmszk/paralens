//! Kafka configuration from environment.

/// Kafka client configuration loaded from environment.
#[derive(Clone, Debug)]
pub struct KafkaConfig {
    /// Bootstrap brokers, e.g. `localhost:9092` or `kafka:9092`.
    pub bootstrap_servers: String,
}

impl KafkaConfig {
    /// Load from environment. Uses `KAFKA_BOOTSTRAP_SERVERS` (default: `localhost:9092`).
    pub fn from_env() -> Self {
        let bootstrap_servers = std::env::var("KAFKA_BOOTSTRAP_SERVERS")
            .unwrap_or_else(|_| "localhost:9092".to_owned());
        Self { bootstrap_servers }
    }

    /// Return true if Kafka is configured (e.g. not disabled).
    pub fn enabled(&self) -> bool {
        !self.bootstrap_servers.is_empty()
    }
}
