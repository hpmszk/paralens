//! On-chain `decimals()` fetcher with local cache.

use alloy_primitives::Address;
use std::collections::HashMap;
use tokio::sync::Mutex;

use super::constants;
use super::rpc::RpcClient;
use super::token_safety;
use super::PriceError;

/// Caches `decimals()` results keyed by token address (immutable per token).
pub struct DecimalsCache {
    cache: Mutex<HashMap<Address, u8>>,
}

impl DecimalsCache {
    pub fn new() -> Self {
        // Pre-seed with known decimals.
        let seed: HashMap<Address, u8> = constants::KNOWN_DECIMALS.clone();
        Self {
            cache: Mutex::new(seed),
        }
    }

    /// Resolve decimals for `token`. Checks local cache first, then known map,
    /// then falls back to on-chain `decimals()` call.
    pub async fn get(
        &self,
        rpc: &RpcClient,
        token: Address,
        block_number: u64,
    ) -> Result<u8, PriceError> {
        {
            let guard = self.cache.lock().await;
            if let Some(&d) = guard.get(&token) {
                return Ok(d);
            }
        }

        let data = constants::SEL_DECIMALS.to_vec();
        let result = rpc
            .eth_call(token, &data, block_number)
            .await
            .map_err(|_| PriceError::BadDecimals)?;

        if result.len() < 32 {
            return Err(PriceError::BadDecimals);
        }

        // decimals() returns uint8 abi-encoded as a 32-byte word.
        let val = result[31];
        if !token_safety::validate_decimals(val) {
            return Err(PriceError::BadDecimals);
        }

        let mut guard = self.cache.lock().await;
        guard.insert(token, val);
        Ok(val)
    }
}
