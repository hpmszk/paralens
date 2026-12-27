//! `check_recipient`: is this address a lookalike planted in a wallet's
//! history? Free. Reads the files `paralens twins follow` publishes.

use std::path::Path as FsPath;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use alloy_primitives::Address;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_error, ApiError, AppState};

pub const ROUTE: &str = "/v1/recipients/{chain}/{wallet}/{recipient}";
pub const DESCRIPTION: &str = "Check an address before paying it: is it a lookalike that a bot planted in this wallet's history (address poisoning)? Compares the recipient with every forged transfer aimed at the wallet in the last 24 hours. Ethereum, USDT and USDC payments. Free.";

/// Older data than this could miss a fresh trap, so it is not served.
const MAX_AGE_SECONDS: u64 = 1800;
/// Matching ends that no unrelated pair is expected to share (1 in 16^7).
const LEADING: usize = 3;
const TRAILING: usize = 4;

#[derive(Deserialize)]
struct Twin {
    twin: Address,
    original: Address,
    kind: String,
    first: u64,
    tx: String,
    paid_micros: u64,
    paid_time: u64,
    paid_tx: String,
}

#[derive(Deserialize)]
struct Head {
    block: u64,
    time: u64,
}

fn alike(a: &Address, b: &Address) -> bool {
    let (a, b) = (format!("{a:x}"), format!("{b:x}"));
    a[..LEADING] == b[..LEADING] && a[40 - TRAILING..] == b[40 - TRAILING..]
}

fn usd(micros: u64) -> String {
    format!("{}.{:02}", micros / 1_000_000, micros % 1_000_000 / 10_000)
}

fn evidence(t: &Twin) -> Value {
    json!({
        "twin": t.twin.to_checksum(None),
        "imitates": t.original.to_checksum(None),
        "real_payment": {"tx": t.paid_tx, "time": t.paid_time, "usd": usd(t.paid_micros)},
        "forged_transfer": {"tx": t.tx, "time": t.first, "method": t.kind},
    })
}

fn unavailable() -> ApiError {
    api_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "stale_data",
        "address-poisoning data is not up to date right now; do not treat this as a clean result",
    )
}

/// The check (shared by REST and MCP).
///
/// # Errors
/// 404 for a chain without coverage, 400 for a bad address, 503 when the
/// follower's files are missing or too old to rely on.
pub async fn check(
    state: &AppState,
    chain: u64,
    wallet: &str,
    recipient: &str,
) -> Result<Value, ApiError> {
    if chain != 1 {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "unsupported_chain",
            "check_recipient covers Ethereum (chain 1) only",
        ));
    }
    let parse = |field: &str, s: &str| -> Result<Address, ApiError> {
        s.parse().map_err(|_| {
            api_error(
                StatusCode::BAD_REQUEST,
                "invalid_address",
                format!("{field} must be 0x followed by 40 hex digits"),
            )
        })
    };
    let wallet = parse("wallet", wallet)?;
    let recipient = parse("recipient", recipient)?;
    let dir = state.twins_dir.as_deref().ok_or_else(unavailable)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (head, twins) = read(dir, &wallet).await.ok_or_else(unavailable)?;
    if now.saturating_sub(head.time) > MAX_AGE_SECONDS {
        return Err(unavailable());
    }
    Ok(answer(&head, &twins, wallet, recipient))
}

async fn read(dir: &FsPath, wallet: &Address) -> Option<(Head, Vec<Twin>)> {
    // The head is read first: a file written in between only makes the
    // answer fresher than it claims.
    let head = tokio::fs::read(dir.join("live.json")).await.ok()?;
    let head: Head = serde_json::from_slice(&head).ok()?;
    let shard = format!("{wallet:x}")[..3].to_string();
    let shard = tokio::fs::read(dir.join("w").join(format!("{shard}.json")))
        .await
        .ok()?;
    let mut shard: std::collections::HashMap<Address, Vec<Twin>> =
        serde_json::from_slice(&shard).ok()?;
    Some((head, shard.remove(wallet).unwrap_or_default()))
}

fn answer(head: &Head, twins: &[Twin], wallet: Address, recipient: Address) -> Value {
    let planted = twins.iter().find(|t| t.twin == recipient);
    let copied: Vec<&Twin> = twins.iter().filter(|t| t.original == recipient).collect();
    let near = twins.iter().find(|t| alike(&t.original, &recipient));
    let (verdict, summary, proof) = if let Some(t) = planted {
        (
            "planted_twin",
            format!(
                "Do not pay this address. It imitates {}, which this wallet paid, and was planted in its history.",
                t.original.to_checksum(None)
            ),
            vec![evidence(t)],
        )
    } else if !copied.is_empty() {
        (
            "genuine_but_copied",
            format!(
                "This wallet paid this address before. {} lookalike(s) of it were planted since, so compare every character.",
                copied.len()
            ),
            copied.iter().take(10).map(|t| evidence(t)).collect(),
        )
    } else if let Some(t) = near {
        (
            "lookalike",
            format!(
                "This address has the same ends as {}, which this wallet paid, but it is a different address.",
                t.original.to_checksum(None)
            ),
            vec![evidence(t)],
        )
    } else {
        (
            "not_flagged",
            "No planted lookalike matches this address in the window covered. This is not proof that it is the address you meant.".to_string(),
            Vec::new(),
        )
    };
    json!({
        "chain_id": 1,
        "wallet": wallet.to_checksum(None),
        "recipient": recipient.to_checksum(None),
        "verdict": verdict,
        "summary": summary,
        "basis": "observed",
        "evidence": proof,
        "lookalikes_aimed_at_wallet": twins.len(),
        "coverage": {
            "as_of_block": head.block,
            "as_of_time": head.time,
            "window_hours": 24,
            "payments": "USDT and USDC transfers of at least $1",
        },
    })
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    Path((chain, wallet, recipient)): Path<(u64, String, String)>,
) -> Result<Json<Value>, ApiError> {
    check(&state, chain, &wallet, &recipient).await.map(Json)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const WALLET: &str = "0xabc1f43cfaee3b943f595531153bbc0f2d864723";
    pub const TWIN: &str = "0xab3f7e1d9ca72415daa25586cce6c828bb55beb5";
    pub const ORIGINAL: &str = "0xab3f045d0d20d15e916b940edb5adfed67b1beb5";

    /// Files as the follower writes them, `age` seconds old.
    pub fn publish(dir: &FsPath, age: u64) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        std::fs::create_dir_all(dir.join("w")).unwrap();
        std::fs::write(
            dir.join("live.json"),
            json!({"block": 100, "time": now - age, "chain": 1}).to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("w/abc.json"),
            json!({WALLET: [{"twin": TWIN, "original": ORIGINAL, "kind": "other_token", "count": 1, "first": 20, "last": 20, "tx": "0x01", "paid_micros": 800_000_000u64, "paid_time": 10, "paid_tx": "0x02"}]}).to_string(),
        )
        .unwrap();
    }

    fn state(dir: &FsPath) -> AppState {
        let mut s = AppState::new(
            dir.to_path_buf(),
            paralens_jobs::FindingsIndex::default(),
            paralens_telemetry::Registry::new(),
        );
        s.twins_dir = Some(dir.to_path_buf());
        s
    }

    #[tokio::test]
    async fn every_verdict() {
        let dir = tempfile::tempdir().unwrap();
        publish(dir.path(), 30);
        let s = state(dir.path());
        let verdict = |recipient: &'static str| {
            let s = &s;
            async move { check(s, 1, WALLET, recipient).await.unwrap() }
        };
        let v = verdict(TWIN).await;
        assert_eq!(v["verdict"], "planted_twin");
        assert_eq!(v["evidence"][0]["real_payment"]["usd"], "800.00");
        assert_eq!(v["evidence"][0]["forged_transfer"]["tx"], "0x01");
        assert_eq!(verdict(ORIGINAL).await["verdict"], "genuine_but_copied");
        // Same ends, never seen in a transfer.
        let near = "0xab3000000000000000000000000000000000beb5";
        assert!(check(&s, 1, WALLET, &near[..41]).await.is_err());
        assert_eq!(verdict(near).await["verdict"], "lookalike");
        let other = "0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2";
        let v = verdict(other).await;
        assert_eq!(v["verdict"], "not_flagged");
        assert_eq!(v["lookalikes_aimed_at_wallet"], 1);
    }

    #[tokio::test]
    async fn old_or_missing_data_is_never_a_clean_result() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(dir.path());
        let missing = check(&s, 1, WALLET, TWIN).await.unwrap_err();
        assert_eq!(missing.code, "stale_data");
        publish(dir.path(), MAX_AGE_SECONDS + 60);
        let stale = check(&s, 1, WALLET, TWIN).await.unwrap_err();
        assert_eq!(stale.code, "stale_data");
        let base = check(&s, 8453, WALLET, TWIN).await.unwrap_err();
        assert_eq!(base.code, "unsupported_chain");
    }
}
