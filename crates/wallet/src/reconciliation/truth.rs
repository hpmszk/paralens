//! On-chain ground truth for balances — the reconciliation oracle.
//!
//! For any (holder, asset, block) the engine's *computed* balance must equal the
//! chain's actual balance. This trait is how we read that actual balance:
//! `balanceOf(holder)` for ERC-20s (a trivial `eth_call`) and `eth_getBalance`
//! for native ETH, both at a historical block (archive node required). A
//! map-backed [`FixtureBalanceTruth`] serves the same interface offline for
//! hermetic tests.

use alloy_primitives::{Address, U256};
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use std::collections::HashMap;

/// `balanceOf(address)` selector — `keccak256("balanceOf(address)")[..4]`.
const BALANCE_OF_SELECTOR: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];

#[async_trait]
pub trait BalanceTruth: Send + Sync {
    /// The ERC-20 `token`'s balance for `holder` at `block`.
    async fn erc20_balance(&self, token: Address, holder: Address, block: u64) -> Result<U256>;
    /// The native ETH balance for `holder` at `block`.
    async fn native_balance(&self, holder: Address, block: u64) -> Result<U256>;
}

/// Live truth from an archive JSON-RPC endpoint (QuickNode/Chainnodes). Reads are
/// exact and need no storage-slot interpretation — `balanceOf` is a contract call.
#[derive(Clone)]
pub struct RpcBalanceTruth {
    client: reqwest::Client,
    url: String,
}

impl RpcBalanceTruth {
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            url: url.into(),
        }
    }

    async fn rpc(&self, method: &str, params: serde_json::Value) -> Result<serde_json::Value> {
        let body = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": method, "params": params,
        });
        let resp = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("rpc {method} send"))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .with_context(|| format!("rpc {method} decode"))?;
        if let Some(err) = value.get("error") {
            return Err(anyhow!("rpc {method} error: {err}"));
        }
        value
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow!("rpc {method}: missing result"))
    }

    fn parse_u256(result: &serde_json::Value) -> Result<U256> {
        let s = result
            .as_str()
            .ok_or_else(|| anyhow!("result not a string"))?;
        let s = s.strip_prefix("0x").unwrap_or(s);
        if s.is_empty() {
            return Ok(U256::ZERO);
        }
        U256::from_str_radix(s, 16).with_context(|| format!("parse u256 from {s}"))
    }
}

#[async_trait]
impl BalanceTruth for RpcBalanceTruth {
    async fn erc20_balance(&self, token: Address, holder: Address, block: u64) -> Result<U256> {
        // calldata = selector ++ left-padded holder address (32 bytes).
        let mut data = Vec::with_capacity(36);
        data.extend_from_slice(&BALANCE_OF_SELECTOR);
        data.extend_from_slice(&[0u8; 12]);
        data.extend_from_slice(holder.as_slice());
        let result = self
            .rpc(
                "eth_call",
                serde_json::json!([
                    {
                        "to": format!("0x{}", hex::encode(token.as_slice())),
                        "data": format!("0x{}", hex::encode(&data)),
                    },
                    format!("0x{block:x}")
                ]),
            )
            .await?;
        Self::parse_u256(&result)
    }

    async fn native_balance(&self, holder: Address, block: u64) -> Result<U256> {
        let result = self
            .rpc(
                "eth_getBalance",
                serde_json::json!([
                    format!("0x{}", hex::encode(holder.as_slice())),
                    format!("0x{block:x}")
                ]),
            )
            .await?;
        Self::parse_u256(&result)
    }
}

/// Offline, map-backed truth for hermetic tests. Unknown lookups default to zero
/// (an address that never held the asset), matching chain semantics.
#[derive(Debug, Clone, Default)]
pub struct FixtureBalanceTruth {
    erc20: HashMap<(Address, Address, u64), U256>,
    native: HashMap<(Address, u64), U256>,
}

impl FixtureBalanceTruth {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_erc20(&mut self, token: Address, holder: Address, block: u64, balance: U256) {
        self.erc20.insert((token, holder, block), balance);
    }

    pub fn set_native(&mut self, holder: Address, block: u64, balance: U256) {
        self.native.insert((holder, block), balance);
    }
}

#[async_trait]
impl BalanceTruth for FixtureBalanceTruth {
    async fn erc20_balance(&self, token: Address, holder: Address, block: u64) -> Result<U256> {
        Ok(self
            .erc20
            .get(&(token, holder, block))
            .copied()
            .unwrap_or(U256::ZERO))
    }

    async fn native_balance(&self, holder: Address, block: u64) -> Result<U256> {
        Ok(self
            .native
            .get(&(holder, block))
            .copied()
            .unwrap_or(U256::ZERO))
    }
}
