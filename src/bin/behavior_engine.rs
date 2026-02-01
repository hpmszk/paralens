//! Behavior engine: consumes actions.normalized.v1, applies rules, produces signals.behavior.v1.
//! Run with: cargo run --bin behavior_engine

use paralens::db::Database;
use paralens::engine::{
    RuleConfig, SIGNALS_BEHAVIOR_TOPIC, SlidingWindow, evaluate_rules, rule_config_from_metadata,
};
use paralens::kafka::ensure_topic;
use paralens::normalize::{NORMALIZED_ACTIONS_TOPIC, NormalizedAction};
use paralens::repositories::RuleMetadataRepository;
use rdkafka::Message;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{Consumer, StreamConsumer};
use rdkafka::producer::{FutureProducer, FutureRecord};
use std::time::Duration;

fn default_rules() -> Vec<RuleConfig> {
    vec![RuleConfig {
        rule_id: "SWAP_FREQ".to_owned(),
        version: "1.0".to_owned(),
        window: "1h".to_owned(),
        window_secs: 3600,
        severity_min: 0.6,
        severity_max: 0.9,
        enabled: true,
    }]
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init().unwrap();
    let bootstrap =
        std::env::var("KAFKA_BOOTSTRAP_SERVERS").unwrap_or_else(|_| "localhost:9092".to_owned());

    let rules: Vec<RuleConfig> = if std::env::var("DATABASE_URL").is_ok() {
        let db = Database::new(None).await?;
        let pool = db.pool();
        let rows = RuleMetadataRepository::list_enabled(pool).await?;
        rows.into_iter()
            .map(|r| {
                rule_config_from_metadata(
                    &r.rule_id,
                    &r.version,
                    r.description.as_deref(),
                    &r.window,
                    r.severity_min,
                    r.severity_max,
                    r.enabled,
                )
            })
            .collect()
    } else {
        default_rules()
    };
    let window_secs = rules.iter().map(|r| r.window_secs).max().unwrap_or(3600);
    let mut sliding = SlidingWindow::new(window_secs);

    println!(
        "Behavior engine: {} -> {} ({} rules)",
        NORMALIZED_ACTIONS_TOPIC,
        SIGNALS_BEHAVIOR_TOPIC,
        rules.len()
    );

    let consumer: StreamConsumer = ClientConfig::new()
        .set("bootstrap.servers", &bootstrap)
        .set("group.id", "paralens-behavior-engine")
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "true")
        .create()?;
    consumer.subscribe([NORMALIZED_ACTIONS_TOPIC].as_slice())?;

    let producer: FutureProducer = ClientConfig::new()
        .set("bootstrap.servers", &bootstrap)
        .set("message.timeout.ms", "5000")
        .create()?;

    ensure_topic(&bootstrap, SIGNALS_BEHAVIOR_TOPIC).await?;

    loop {
        match tokio::time::timeout(Duration::from_secs(5), consumer.recv()).await {
            Ok(Ok(msg)) => {
                let payload = match msg.payload() {
                    Some(p) => p,
                    None => continue,
                };
                let action: NormalizedAction = match serde_json::from_slice(payload) {
                    Ok(a) => a,
                    Err(e) => {
                        eprintln!("invalid action: {}", e);
                        continue;
                    }
                };
                let now_secs = action.timestamp;
                let actions_in_window = sliding.push(&action, now_secs);
                let signals = evaluate_rules(&rules, &action.from, &actions_in_window, now_secs);
                for sig in signals {
                    let payload = serde_json::to_vec(&sig)?;
                    let _ = producer
                        .send(
                            FutureRecord::to(SIGNALS_BEHAVIOR_TOPIC)
                                .payload(&payload)
                                .key(&sig.entity),
                            Duration::from_secs(5),
                        )
                        .await;
                    println!(
                        "signal {} entity={} score={}",
                        sig.rule_id, sig.entity, sig.score
                    );
                }
            }
            Ok(Err(e)) => return Err(anyhow::anyhow!("recv error: {}", e)),
            Err(_) => {}
        }
    }
}
