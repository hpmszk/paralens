//! ERC-20 balance reads.
//!
//! `ERC20LOGPROCESSOR` is the single most common campaign type — 490 of the 835
//! live opportunities surveyed — and it rewards *holding a balance*. Holding
//! emits no transactions, so an address can look entirely inactive on a block
//! explorer while holding the majority of an incentivized vault. A balance read
//! is the only way to see it.

use alloy_primitives::{Address, U256};

use crate::adapters::rpc::{abi_address, abi_word, RpcClient};
use crate::adapters::AdapterError;

/// `balanceOf(address)`
const BALANCE_OF: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];
/// `totalSupply()`
const TOTAL_SUPPLY: [u8; 4] = [0x18, 0x16, 0x0d, 0xdd];
/// `decimals()`
const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];

/// Reads balances of one token.
#[derive(Debug, Clone)]
pub struct Erc20Reader {
    rpc: RpcClient,
    token: Address,
}

impl Erc20Reader {
    #[must_use]
    pub fn new(rpc: RpcClient, token: Address) -> Self {
        Self { rpc, token }
    }

    pub async fn balance_of(&self, holder: Address, block: u64) -> Result<U256, AdapterError> {
        let mut data = BALANCE_OF.to_vec();
        data.extend_from_slice(&abi_address(holder));
        let returned = self.rpc.call(self.token, data, block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc20",
            call: "balanceOf",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(U256::from_be_bytes(word))
    }

    pub async fn total_supply(&self, block: u64) -> Result<U256, AdapterError> {
        let returned = self
            .rpc
            .call(self.token, TOTAL_SUPPLY.to_vec(), block)
            .await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc20",
            call: "totalSupply",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(U256::from_be_bytes(word))
    }

    pub async fn decimals(&self, block: u64) -> Result<u8, AdapterError> {
        let returned = self.rpc.call(self.token, DECIMALS.to_vec(), block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc20",
            call: "decimals",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(word[31])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_match_their_signatures() {
        // Guards against a transposed byte turning a balance read into some
        // other function that happens to return 32 bytes.
        assert_eq!(hex::encode(BALANCE_OF), "70a08231");
        assert_eq!(hex::encode(TOTAL_SUPPLY), "18160ddd");
        assert_eq!(hex::encode(DECIMALS), "313ce567");
    }
}
