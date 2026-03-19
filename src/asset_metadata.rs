//! Asset metadata enrichment for API output.
//!
//! Fetches token metadata from Alchemy (`alchemy_getTokenMetadata`) when an
//! ETH JSON-RPC URL is configured, with local fallbacks for common assets.

use std::collections::{HashMap, HashSet};

use alloy_primitives::Address;
use serde::Deserialize;

use crate::engine::{AssetId, FlowState, Primitive, Transfer};
use crate::pnl::types::TransactionPnL;
use crate::semantic::SemanticClassification;

#[derive(Clone, Debug, Default)]
pub struct AssetMetadata {
    pub symbol: Option<String>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AssetMetadataMap {
    by_asset: HashMap<AssetId, AssetMetadata>,
}

impl AssetMetadataMap {
    pub fn insert(&mut self, asset: AssetId, metadata: AssetMetadata) {
        self.by_asset.insert(asset, metadata);
    }

    pub fn get(&self, asset: &AssetId) -> Option<&AssetMetadata> {
        self.by_asset.get(asset)
    }
}

#[derive(Deserialize)]
struct AlchemyResponse {
    result: Option<AlchemyTokenMetadata>,
}

#[derive(Deserialize)]
struct AlchemyTokenMetadata {
    name: Option<String>,
    symbol: Option<String>,
}

fn known_token_metadata(address: Address) -> Option<AssetMetadata> {
    use crate::pnl::price::constants::{DAI, USDC, USDT, WBTC, WETH};

    if address == WETH {
        return Some(AssetMetadata {
            symbol: Some("WETH".to_string()),
            name: Some("Wrapped Ether".to_string()),
        });
    }
    if address == USDC {
        return Some(AssetMetadata {
            symbol: Some("USDC".to_string()),
            name: Some("USD Coin".to_string()),
        });
    }
    if address == USDT {
        return Some(AssetMetadata {
            symbol: Some("USDT".to_string()),
            name: Some("Tether USD".to_string()),
        });
    }
    if address == DAI {
        return Some(AssetMetadata {
            symbol: Some("DAI".to_string()),
            name: Some("Dai Stablecoin".to_string()),
        });
    }
    if address == WBTC {
        return Some(AssetMetadata {
            symbol: Some("WBTC".to_string()),
            name: Some("Wrapped BTC".to_string()),
        });
    }
    None
}

async fn fetch_alchemy_token_metadata(rpc_url: &str, token: Address) -> Option<AssetMetadata> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "alchemy_getTokenMetadata",
        "params": [format!("0x{}", hex::encode(token.as_slice()))]
    });
    let client = reqwest::Client::new();
    let resp = client.post(rpc_url).json(&body).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let parsed = resp.json::<AlchemyResponse>().await.ok()?;
    let result = parsed.result?;
    Some(AssetMetadata {
        symbol: result.symbol,
        name: result.name,
    })
}

fn collect_assets(
    transfers: &[Transfer],
    flow_state: &FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    pnl: Option<&TransactionPnL>,
) -> HashSet<AssetId> {
    let mut assets = HashSet::new();
    for t in transfers {
        assets.insert(t.asset);
    }
    for ((_, asset), _) in &flow_state.per_address_asset {
        assets.insert(*asset);
    }
    for p in primitives {
        for asset in &p.involved_assets {
            assets.insert(*asset);
        }
    }
    for step in &semantic.economic_narrative.route {
        assets.insert(step.input_asset);
        assets.insert(step.output_asset);
    }
    for profit in &semantic.economic_narrative.profit {
        assets.insert(profit.asset);
    }
    if let Some(p) = pnl {
        for a in &p.per_asset_net {
            assets.insert(a.asset);
        }
    }
    assets
}

pub async fn fetch_asset_metadata_for_response(
    rpc_url: Option<&str>,
    transfers: &[Transfer],
    flow_state: &FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    pnl: Option<&TransactionPnL>,
) -> AssetMetadataMap {
    let mut metadata = AssetMetadataMap::default();
    metadata.insert(
        AssetId::NativeEth,
        AssetMetadata {
            symbol: Some("ETH".to_string()),
            name: Some("Ether".to_string()),
        },
    );

    let assets = collect_assets(transfers, flow_state, primitives, semantic, pnl);
    for asset in assets {
        if let AssetId::Erc20(token) = asset {
            if let Some(known) = known_token_metadata(token) {
                metadata.insert(asset, known);
                continue;
            }
            if let Some(url) = rpc_url {
                if let Some(fetched) = fetch_alchemy_token_metadata(url, token).await {
                    metadata.insert(asset, fetched);
                }
            }
        }
    }
    metadata
}
