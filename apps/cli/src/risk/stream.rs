//! Prices and traders, from the venue's websocket. Listening costs none of the
//! request allowance, and prices arrive every second.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures::{SinkExt as _, StreamExt as _};
use paralens_risk::hyperliquid::watch::Marks;
use reqwest::header;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use super::now_ms;

const STREAM_URL: &str = "https://api.hyperliquid.xyz/ws";
/// The venue allows 1000 subscriptions per IP address.
const MAX_SUBSCRIPTIONS: usize = 990;
/// The venue closes a connection that has been quiet for a minute.
const PING_EVERY: Duration = Duration::from_secs(30);
/// Prices come every second, so silence this long means a dead connection.
const SILENT_AFTER: Duration = Duration::from_secs(20);
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// How often prices are handed over to be judged.
const SNAPSHOT_EVERY: Duration = Duration::from_secs(2);
/// The first prices of every market arrive over some seconds after connecting.
const SETTLE: Duration = Duration::from_secs(10);
/// Traders waiting to be looked at. More trade than can be read.
const MAX_TRADERS: usize = 5_000;

/// What to listen to.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Topics {
    /// Markets whose mark price is needed.
    pub marks: Vec<String>,
    /// Markets whose traders are wanted, as many as the venue allows.
    pub trades: Vec<String>,
}

#[derive(Default)]
struct Heard {
    marks: Marks,
    traders: BTreeSet<String>,
}

/// A connection that is kept open in the background.
#[derive(Default)]
pub struct Stream {
    topics: Topics,
    task: Option<JoinHandle<()>>,
    heard: Arc<Mutex<Heard>>,
    snapshots: Option<mpsc::Receiver<(u64, Marks)>>,
}

impl Stream {
    /// Listen to these topics, reconnecting only if they changed.
    pub fn follow(&mut self, topics: Topics) {
        if self.task.is_some() && self.topics == topics {
            return;
        }
        self.stop();
        self.topics = topics.clone();
        let (send, receive) = mpsc::channel(64);
        self.snapshots = Some(receive);
        let heard = Arc::clone(&self.heard);
        self.task = Some(tokio::spawn(async move {
            loop {
                if let Err(error) = listen(&topics, &heard, &send).await {
                    tracing::warn!("stream: {error:#}");
                }
                tokio::time::sleep(RETRY_AFTER).await;
            }
        }));
    }

    /// The oldest prices not yet judged, and when they were current.
    pub fn next_marks(&mut self) -> Option<(u64, Marks)> {
        self.snapshots.as_mut()?.try_recv().ok()
    }

    /// Someone seen trading since the last call for which `wanted` holds.
    pub fn next_trader(&self, wanted: impl Fn(&str) -> bool) -> Option<String> {
        let mut heard = lock(&self.heard);
        while let Some(trader) = heard.traders.pop_first() {
            if wanted(&trader) {
                return Some(trader);
            }
        }
        None
    }

    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock(heard: &Mutex<Heard>) -> std::sync::MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn listen(
    topics: &Topics,
    heard: &Mutex<Heard>,
    snapshots: &mpsc::Sender<(u64, Marks)>,
) -> Result<()> {
    // Through reqwest, so that proxies and certificates work as they do for
    // every other request. An upgrade needs HTTP/1.
    let response = reqwest::Client::builder()
        .http1_only()
        .connect_timeout(Duration::from_secs(30))
        .build()?
        .get(STREAM_URL)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, generate_key())
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    if response.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
        bail!("HTTP {}", response.status());
    }
    let connection = response
        .upgrade()
        .await
        .map_err(reqwest::Error::without_url)?;
    let socket = WebSocketStream::from_raw_socket(connection, Role::Client, None).await;
    let (mut write, mut read) = socket.split();
    let marks = topics.marks.iter().map(|coin| ("activeAssetCtx", coin));
    let trades = topics.trades.iter().map(|coin| ("trades", coin));
    for (kind, coin) in marks.chain(trades).take(MAX_SUBSCRIPTIONS) {
        let subscription = json!({"type": kind, "coin": coin});
        let subscribe = json!({"method": "subscribe", "subscription": subscription});
        write.send(Message::text(subscribe.to_string())).await?;
    }
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut snapshot = tokio::time::interval_at(Instant::now() + SETTLE, SNAPSHOT_EVERY);
    let mut priced = Instant::now();
    let mut fresh = false;
    loop {
        tokio::select! {
            message = read.next() => {
                if let Message::Text(text) = message.context("closed by the venue")?? {
                    if hear(&text, heard) {
                        priced = Instant::now();
                        fresh = true;
                    }
                }
            }
            _ = ping.tick() => {
                write.send(Message::text(r#"{"method":"ping"}"#)).await?;
            }
            _ = snapshot.tick() => {
                if priced.elapsed() > SILENT_AFTER {
                    bail!("no prices for {} seconds", SILENT_AFTER.as_secs());
                }
                if std::mem::take(&mut fresh) {
                    let marks = lock(heard).marks.clone();
                    // Full means the reader is stuck. It logs the gap itself.
                    let _ = snapshots.try_send((now_ms()?, marks));
                }
            }
        }
    }
}

/// Keep what a message says. True if it was a price.
fn hear(message: &str, heard: &Mutex<Heard>) -> bool {
    let Ok(message) = serde_json::from_str::<Value>(message) else {
        return false;
    };
    let data = &message["data"];
    match message["channel"].as_str() {
        Some("activeAssetCtx") => {
            let mark = data["ctx"]["markPx"].as_str().and_then(|p| p.parse().ok());
            let (Some(coin), Some(mark)) = (data["coin"].as_str(), mark) else {
                return false;
            };
            lock(heard).marks.insert(coin.to_owned(), mark);
            true
        }
        Some("trades") => {
            let mut heard = lock(heard);
            let trades = data.as_array().into_iter().flatten();
            for user in trades
                .filter_map(|trade| trade["users"].as_array())
                .flatten()
                .filter_map(Value::as_str)
            {
                if heard.traders.len() < MAX_TRADERS {
                    heard.traders.insert(user.to_owned());
                }
            }
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_prices_and_both_sides_of_a_trade_and_nothing_else() {
        let heard = Mutex::new(Heard::default());
        let trades = r#"{"channel":"trades","data":[
            {"coin":"BTC","users":["0xb","0xa"]},{"coin":"BTC","users":["0xa","0xc"]}]}"#;
        let price = r#"{"channel":"activeAssetCtx","data":{"coin":"BTC","ctx":{"markPx":"9.5"}}}"#;
        assert!(!hear(trades, &heard));
        assert!(hear(price, &heard));
        assert!(!hear(r#"{"channel":"pong"}"#, &heard));
        assert!(!hear(r#"{"channel":"error","data":"Too many"}"#, &heard));
        assert!(!hear("not json", &heard));
        let heard = lock(&heard);
        assert_eq!(Vec::from_iter(&heard.traders), ["0xa", "0xb", "0xc"]);
        assert_eq!(heard.marks["BTC"].to_string(), "9.5");
        assert_eq!(heard.marks.len(), 1);
    }
}
