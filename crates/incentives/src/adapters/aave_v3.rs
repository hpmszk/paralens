//! Aave V3 account reads.
//!
//! `getUserAccountData` returns collateral and debt aggregated across **every**
//! reserve the address holds, in the market's base currency. That makes it a
//! property of the address rather than of a campaign position, which is why the
//! result carries [`AccountScope::WholeAccount`] and must never be summed with a
//! venue-scoped reading from another protocol.

use alloy_primitives::{address, Address, U256};
use rust_decimal::Decimal;

use crate::adapters::rpc::{abi_address, abi_word, RpcClient};
use crate::adapters::{AdapterError, LeverageReader};
use crate::economics::equity::{AccountScope, AccountState};

/// `getUserAccountData(address)`
const GET_USER_ACCOUNT_DATA: [u8; 4] = [0xbf, 0x92, 0x85, 0x7c];

/// Base-currency scale. Aave V3 reports USD with 8 decimals on the deployments
/// configured here; a market denominated in ETH would need a different scale,
/// which is why chains are enumerated rather than defaulted.
const BASE_CURRENCY_DECIMALS: u32 = 8;

/// Pool addresses per chain. Enumerated deliberately: falling back to another
/// chain's address would silently read the wrong contract, and Aave's base
/// currency is not USD on every deployment.
const POOLS: &[(u64, Address)] = &[
    // Ethereum mainnet
    (1, address!("87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2")),
    // Base
    (8453, address!("A238Dd80C259a72e81d7e4664a9801593F98d1c5")),
    // Arbitrum One
    (42161, address!("794a61358D6845594F94dc1DB02A252b5b4814aD")),
    // Optimism
    (10, address!("794a61358D6845594F94dc1DB02A252b5b4814aD")),
    // Polygon
    (137, address!("794a61358D6845594F94dc1DB02A252b5b4814aD")),
];

#[must_use]
pub fn pool_for_chain(chain_id: u64) -> Option<Address> {
    POOLS
        .iter()
        .find(|(id, _)| *id == chain_id)
        .map(|(_, address)| *address)
}

/// Reads account-wide collateral and debt from an Aave V3 pool.
#[derive(Debug, Clone)]
pub struct AaveV3Reader {
    rpc: RpcClient,
    pool: Address,
}

impl AaveV3Reader {
    /// # Errors
    /// Returns [`AdapterError::UnknownChain`] when no pool is configured — never
    /// a fallback to another chain's address.
    pub fn for_chain(rpc: RpcClient) -> Result<Self, AdapterError> {
        let chain_id = rpc.chain_id();
        let pool = pool_for_chain(chain_id).ok_or(AdapterError::UnknownChain {
            protocol: "aave_v3",
            chain_id,
        })?;
        Ok(Self { rpc, pool })
    }
}

#[async_trait::async_trait]
impl LeverageReader for AaveV3Reader {
    fn protocol(&self) -> &'static str {
        "aave_v3"
    }

    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError> {
        let mut data = GET_USER_ACCOUNT_DATA.to_vec();
        data.extend_from_slice(&abi_address(address));
        let returned = self.rpc.call(self.pool, data, block).await?;

        // Words 0 and 1 are totalCollateralBase and totalDebtBase.
        let collateral = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "aave_v3",
            call: "getUserAccountData",
            bytes: returned.len(),
            expected: 192,
        })?;
        let debt = abi_word(&returned, 1).ok_or(AdapterError::ShortReturn {
            protocol: "aave_v3",
            call: "getUserAccountData",
            bytes: returned.len(),
            expected: 192,
        })?;

        Ok(AccountState {
            address: format!("{address:#x}"),
            chain_id: self.rpc.chain_id(),
            block,
            scope: AccountScope::WholeAccount,
            gross: base_currency_to_decimal(U256::from_be_bytes(collateral)),
            debt: base_currency_to_decimal(U256::from_be_bytes(debt)),
        })
    }
}

/// Convert a base-currency amount into USD. Saturates to zero on overflow
/// rather than wrapping — an unrepresentable collateral figure yields an
/// obviously-wrong zero that the equity check then refuses, never a wrapped
/// number that looks plausible.
fn base_currency_to_decimal(value: U256) -> Decimal {
    Decimal::from_str_exact(&value.to_string())
        .ok()
        .and_then(|raw| raw.checked_div(Decimal::from(10u64.pow(BASE_CURRENCY_DECIMALS))))
        .unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_matches_its_signature() {
        assert_eq!(hex::encode(GET_USER_ACCOUNT_DATA), "bf92857c");
    }

    #[test]
    fn unconfigured_chains_are_an_error_not_a_fallback() {
        // Reading Ethereum's pool address on an unknown chain would return
        // plausible-looking garbage, so this must never degrade gracefully.
        assert!(pool_for_chain(1).is_some());
        assert!(pool_for_chain(8453).is_some());
        assert!(pool_for_chain(999_999).is_none());
    }

    #[test]
    fn base_currency_scales_by_eight_decimals() {
        // $165,500,030.00 as Aave reports it.
        let raw = U256::from(16_550_003_000_000_000u64);
        assert_eq!(
            base_currency_to_decimal(raw),
            Decimal::from_str_exact("165500030").expect("decimal")
        );
    }

    #[test]
    fn an_unrepresentable_amount_does_not_wrap() {
        assert_eq!(base_currency_to_decimal(U256::MAX), Decimal::ZERO);
    }
}
