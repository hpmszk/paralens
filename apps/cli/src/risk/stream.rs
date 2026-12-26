//! Who is trading, from the venue's websocket. Both sides of every trade are
//! public there, and listening costs none of the request allowance.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures::{SinkExt as _, StreamExt as _};
use reqwest::header;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

const STREAM_URL: &str = "https://api.hyperliquid.xyz/ws";
/// The venue closes a connection that has been quiet for a minute.
const PING_EVERY: Duration = Duration::from_secs(30);
/// A ping is answered, so silence this long means the connection is dead.
const SILENT_AFTER: Duration = Duration::from_secs(90);
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// Addresses seen trading in the followed markets.
#[derive(Default)]
pub struct Traders {
    markets: Vec<String>,
    task: Option<JoinHandle<()>>,
    seen: Option<mpsc::Receiver<Vec<String>>>,
}

impl Traders {
    /// Listen to these markets, reconnecting only if they changed.
    pub fn follow(&mut self, markets: Vec<String>) {
        if self.task.is_some() && self.markets == markets {
            return;
        }
        self.stop();
        let (send, receive) = mpsc::channel(1024);
        self.markets.clone_from(&markets);
        self.seen = Some(receive);
        self.task = Some(tokio::spawn(async move {
            loop {
                if let Err(error) = listen(&markets, &send).await {
                    tracing::warn!("trade stream: {error:#}");
                }
                tokio::time::sleep(RETRY_AFTER).await;
            }
        }));
    }

    /// Everyone seen since the last call.
    pub fn seen(&mut self) -> Vec<String> {
        let mut users = Vec::new();
        if let Some(seen) = &mut self.seen {
            while let Ok(batch) = seen.try_recv() {
                users.extend(batch);
            }
        }
        users
    }

    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for Traders {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn listen(markets: &[String], send: &mpsc::Sender<Vec<String>>) -> Result<()> {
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
    for market in markets {
        let subscribe = json!({
            "method": "subscribe",
            "subscription": {"type": "trades", "coin": market},
        });
        write.send(Message::text(subscribe.to_string())).await?;
    }
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            message = read.next() => {
                heard = tokio::time::Instant::now();
                let message = message.context("closed by the venue")??;
                if let Message::Text(text) = message {
                    let users = traders(&text);
                    // Full means more are waiting than can be read anyway.
                    if !users.is_empty() {
                        let _ = send.try_send(users);
                    }
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENT_AFTER {
                    bail!("no answer for {} seconds", SILENT_AFTER.as_secs());
                }
                write.send(Message::text(r#"{"method":"ping"}"#)).await?;
            }
        }
    }
}

/// Both sides of each trade in a message. Anything else has none.
fn traders(message: &str) -> Vec<String> {
    let Ok(message) = serde_json::from_str::<Value>(message) else {
        return Vec::new();
    };
    if message["channel"] != "trades" {
        return Vec::new();
    }
    let mut users: Vec<String> = message["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|trade| trade["users"].as_array())
        .flatten()
        .filter_map(|user| user.as_str().map(str::to_owned))
        .collect();
    users.sort_unstable();
    users.dedup();
    users
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_sides_of_a_trade_and_nothing_else() {
        let trades = r#"{"channel":"trades","data":[
            {"coin":"BTC","users":["0xb","0xa"]},{"coin":"BTC","users":["0xa","0xc"]}]}"#;
        assert_eq!(traders(trades), ["0xa", "0xb", "0xc"]);
        assert!(traders(r#"{"channel":"pong"}"#).is_empty());
        assert!(traders(r#"{"channel":"error","data":"Too many"}"#).is_empty());
        assert!(traders("not json").is_empty());
    }
}
