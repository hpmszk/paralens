//! Fetch transaction traces from Infura's `trace_transaction` JSON-RPC.
//!
//! Used when HyperSync does not return traces (e.g. free tier). Results are mapped
//! to the same `Trace` type as HyperSync so the rest of the pipeline is unchanged.

use hypersync_client::format::{Address, Hash, Hex, Quantity};
use hypersync_client::simple_types::Trace;
use serde::Deserialize;
use std::collections::HashMap;

const INFURA_MAINNET_URL: &str = "https://mainnet.infura.io/v3";

/// Minimal struct for Infura's trace_transaction result (one trace).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InfuraTraceItem {
    #[serde(default)]
    action: InfuraTraceAction,
    #[serde(default)]
    trace_address: Option<Vec<u64>>,
    #[serde(default)]
    #[allow(dead_code)]
    transaction_hash: Option<String>,
    #[serde(rename = "type", default)]
    type_: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InfuraTraceAction {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

/// JSON-RPC response: result may be array of traces or a single tx object (Infura quirk).
#[derive(Debug, Deserialize)]
struct InfuraRpcResponse {
    result: Option<serde_json::Value>,
    error: Option<InfuraRpcError>,
}

/// When Infura returns a transaction object instead of trace array, we parse this and synthesize one top-level trace.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InfuraTxLike {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

#[derive(Debug, Deserialize)]
struct InfuraRpcError {
    message: String,
}

/// Fetches traces for the given transaction hash from Infura and converts them
/// to HyperSync-style `Trace` so they can be merged with HyperSync data.
///
/// Requires `INFURA_API_KEY` (or pass `api_key`). Uses Ethereum mainnet.
pub async fn fetch_traces_for_tx(
    api_key: &str,
    tx_hash: &str,
) -> anyhow::Result<Vec<Trace>> {
    let url = format!("{}/{}", INFURA_MAINNET_URL, api_key.trim());
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "trace_transaction",
        "params": [tx_hash],
        "id": 1
    });

    let client = reqwest::Client::new();
    let res = client
        .post(&url)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await?;
    // dbg!(&res);
    let status = res.status();
    let text = res.text().await?;
    // dbg!(&text);
    if !status.is_success() {
        anyhow::bail!("Infura HTTP {}: {}", status, text);
    }

    let rpc: InfuraRpcResponse = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("Infura response parse error: {}: {}", e, text))?;
    // dbg!("rpc",&rpc);
    if let Some(err) = rpc.error {
        anyhow::bail!("Infura RPC error: {}", err.message);
    }
    // dbg!("idk 0");
    let tx_hash_bytes = hex_to_hash(tx_hash)?;
    // dbg!("idk 1",&tx_hash_bytes);
    let traces = match rpc.result {
        Some(serde_json::Value::Array(arr)) => {
            // dbg!("here : 1");
            let mut out = Vec::with_capacity(arr.len());
            for v in arr {
                if let Ok(item) = serde_json::from_value::<InfuraTraceItem>(v) {
                    out.push(infura_trace_to_hypersync(&item, &tx_hash_bytes));
                }
            }
            // dbg!("here : 2",&out);
            out
        }
        Some(val) => {
            // dbg!("here : 3");

            if val.is_object() {
                // dbg!("here : 4");
                if let Ok(tx) = serde_json::from_value::<InfuraTxLike>(val) {
                    // dbg!("here : 5");
                    let from = tx.from.as_deref().and_then(|s| Address::decode_hex(s).ok());
                    let to = tx.to.as_deref().and_then(|s| Address::decode_hex(s).ok());
                    let value = tx.value.as_deref().and_then(|s| Quantity::decode_hex(s).ok());
                    // dbg!("here : 6");
                    let vec = vec![Trace {
                        from,
                        to,
                        value,
                        trace_address: Some(vec![]),
                        transaction_hash: Some(Hash::from(tx_hash_bytes)),
                        type_: Some("call".to_string()),
                        ..Default::default()
                    }];
                    // dbg!("here : 7",&vec);
                    vec
                    
                } else {
                    // dbg!("here : 8");
                    log::debug!("Infura result was object but could not parse as tx (from/to/value)");
                    vec![]
                }
            } else {
                // dbg!("here : 9");
                log::debug!(
                    "Infura trace_transaction did not return an array or tx object"
                );
                vec![]
            }
        }
        None => {         
            // dbg!("here : 10");
        vec![]},
    };
    // dbg!(
    //     &traces
    // );
    Ok(traces)
}

fn infura_trace_to_hypersync(item: &InfuraTraceItem, tx_hash: &[u8; 32]) -> Trace {
    let from = item
        .action
        .from
        .as_deref()
        .and_then(|s| Address::decode_hex(s).ok());
    let to = item
        .action
        .to
        .as_deref()
        .and_then(|s| Address::decode_hex(s).ok());
    let value = item
        .action
        .value
        .as_deref()
        .and_then(|s| Quantity::decode_hex(s).ok());

    Trace {
        from,
        to,
        value,
        trace_address: item.trace_address.clone(),
        transaction_hash: Some(Hash::from(*tx_hash)),
        type_: item.type_.clone(),
        ..Default::default()
    }
}

fn hex_to_hash(hex: &str) -> anyhow::Result<[u8; 32]> {
    let bytes = decode_hex_prefixed(hex)?;
    let arr: [u8; 32] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected 32-byte hash, got {} bytes", bytes.len()))?;
    Ok(arr)
}

fn decode_hex_prefixed(hex: &str) -> anyhow::Result<Vec<u8>> {
    let s = hex.strip_prefix("0x").unwrap_or(hex);
    hex::decode(s).map_err(|e| anyhow::anyhow!("hex decode: {}", e))
}

/// Merges HyperSync traces with Infura traces: for each tx hash in `tx_hashes`,
/// if `trace_by_tx` has no traces for that hash (or is missing), fetches from Infura
/// and inserts. Existing HyperSync traces are left unchanged.
pub async fn fill_traces_from_infura(
    api_key: &str,
    tx_hashes: &[Vec<u8>],
    trace_by_tx: &mut HashMap<Vec<u8>, Vec<Trace>>,
) -> anyhow::Result<()> {
    for key in tx_hashes {
        let has_traces = trace_by_tx
            .get(key)
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        if has_traces {
            continue;
        }
        let hex_hash = format!("0x{}", hex::encode(key));
        match fetch_traces_for_tx(api_key, &hex_hash).await {
            Ok(traces) => {
                trace_by_tx.insert(key.clone(), traces);
            }
            Err(e) => {
                log::warn!("Infura traces for {}: {}", hex_hash, e);
            }
        }
    }
    Ok(())
}
