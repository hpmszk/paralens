//! Kafka client and raw event schema for the event backbone.
//! Topic naming per Purpose §7: raw.erc20.<chain>, etc.

mod config;
mod producer;
mod raw;

pub use config::KafkaConfig;
pub use producer::RawProducer;
pub use raw::{
    KnownEntitySignal, RawErc20Event, SIGNALS_KNOWN_ENTITY_TOPIC, ensure_topic, raw_topic_erc20,
};
