//! ERC-4626 vault positions.
//!
//! `ERC20LOGPROCESSOR` campaigns reward holders of **vault shares**. The vault
//! holds the underlying market position, not the recipient — which is why
//! reading the recipient's Morpho position returns a confident zero, and why
//! every such campaign was previously unmeasurable. What the recipient *does*
//! hold is a share balance, and ERC-4626 defines exactly how to price it:
//! `convertToAssets(balanceOf(holder))`.
//!
//! ## Why debt is zero, and what that does and does not claim
//!
//! A share balance carries no borrowing. The holder deposited assets and
//! received shares; nothing at their address is owed against this position, so
//! `debt` is zero and the equity ratio is 1.
//!
//! That is a claim about **this position**, not about the holder. They may well
//! have borrowed elsewhere to fund the deposit, and this read cannot see it.
//! The engine already carries that caveat structurally:
//! [`crate::economics::equity::independent_capital`] is an `Upper` bound for
//! precisely this reason, so a vault depositor's independent capital is
//! reported as "at most their position", never as "definitely their own money".
//!
//! Nor is it a claim that the vault is unlevered. A MetaMorpho vault supplies
//! into Morpho markets and does not borrow, so there is no leverage inside it to
//! attribute — but a vault that did borrow would need its own reader, and this
//! one would be the wrong tool. That is why selection is by campaign type
//! rather than by sniffing the contract.
//!
//! ## No health factor
//!
//! A supply-only vault position has no liquidation boundary, so
//! `health_factor` is `None` — meaning *unmeasured*, exactly as everywhere else
//! in this crate. It must never be read as "safe": the vault's own markets can
//! suffer bad debt, which would show up as a falling share price rather than as
//! a liquidation of the depositor.

use alloy_primitives::{Address, U256};
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::morpho_blue::scaled_to_decimal;
use crate::adapters::rpc::{abi_address, abi_word, RpcClient};
use crate::adapters::{AdapterError, LeverageReader};
use crate::economics::equity::{AccountScope, AccountState, Denomination};

/// `balanceOf(address)`
const BALANCE_OF: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];
/// `convertToAssets(uint256)`
const CONVERT_TO_ASSETS: [u8; 4] = [0x07, 0xa2, 0xd1, 0x3a];
/// `asset()`
const ASSET: [u8; 4] = [0x38, 0xd5, 0x2e, 0x0f];
/// `decimals()`
const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];

/// The vault's underlying asset and its decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VaultAsset {
    address: Address,
    decimals: u8,
}

/// Reads a holder's position in one ERC-4626 vault.
pub struct Erc4626Reader {
    rpc: RpcClient,
    vault: Address,
    /// Resolved once. A vault's underlying asset is fixed for its lifetime, so
    /// caching cannot go stale.
    asset: std::sync::RwLock<Option<VaultAsset>>,
}

impl std::fmt::Debug for Erc4626Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Erc4626Reader")
            .field("vault", &self.vault)
            .finish_non_exhaustive()
    }
}

impl Erc4626Reader {
    #[must_use]
    pub fn new(rpc: RpcClient, vault: Address) -> Self {
        Self {
            rpc,
            vault,
            asset: std::sync::RwLock::new(None),
        }
    }

    /// The vault's underlying asset, resolved and cached.
    ///
    /// Share decimals and asset decimals routinely differ — a live PayPal USD
    /// vault mints 18-decimal shares against a 6-decimal asset — so the asset's
    /// own decimals are read rather than assumed from the vault's.
    async fn asset(&self, block: u64) -> Result<VaultAsset, AdapterError> {
        if let Some(cached) = self.asset.read().ok().and_then(|guard| *guard) {
            return Ok(cached);
        }

        let returned = self.rpc.call(self.vault, ASSET.to_vec(), block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc4626",
            call: "asset",
            bytes: returned.len(),
            expected: 32,
        })?;
        let address = Address::from_slice(&word[12..32]);
        if address.is_zero() {
            return Err(AdapterError::NotAVault {
                vault: format!("{:#x}", self.vault),
                detail: "asset() returned the zero address",
            });
        }

        let decimals_raw = self.rpc.call(address, DECIMALS.to_vec(), block).await?;
        let decimals =
            abi_word(&decimals_raw, 0)
                .map(|word| word[31])
                .ok_or(AdapterError::ShortReturn {
                    protocol: "erc4626",
                    call: "decimals",
                    bytes: decimals_raw.len(),
                    expected: 32,
                })?;

        let resolved = VaultAsset { address, decimals };
        if let Ok(mut guard) = self.asset.write() {
            *guard = Some(resolved);
        }
        Ok(resolved)
    }

    async fn shares_of(&self, holder: Address, block: u64) -> Result<U256, AdapterError> {
        let mut data = BALANCE_OF.to_vec();
        data.extend_from_slice(&abi_address(holder));
        let returned = self.rpc.call(self.vault, data, block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc4626",
            call: "balanceOf",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(U256::from_be_bytes(word))
    }

    async fn convert_to_assets(&self, shares: U256, block: u64) -> Result<U256, AdapterError> {
        let mut data = CONVERT_TO_ASSETS.to_vec();
        data.extend_from_slice(&shares.to_be_bytes::<32>());
        let returned = self.rpc.call(self.vault, data, block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "erc4626",
            call: "convertToAssets",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(U256::from_be_bytes(word))
    }
}

#[async_trait]
impl LeverageReader for Erc4626Reader {
    fn protocol(&self) -> &'static str {
        "erc4626"
    }

    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError> {
        let asset = self.asset(block).await?;
        let shares = self.shares_of(address, block).await?;

        // A zero share balance is a real reading, not a failure: the recipient
        // was rewarded but does not hold the vault, which is what a forwarded
        // reward looks like. Returning a zero-gross state lets the caller's own
        // forwarding refusal describe it, rather than inventing an error here.
        let assets = if shares.is_zero() {
            U256::ZERO
        } else {
            self.convert_to_assets(shares, block).await?
        };

        let gross = scaled_to_decimal(assets, asset.decimals).ok_or(AdapterError::ShortReturn {
            protocol: "erc4626",
            call: "convertToAssets",
            bytes: 32,
            expected: 32,
        })?;

        Ok(AccountState {
            address: format!("{address:#x}"),
            chain_id: self.rpc.chain_id(),
            block,
            // Scoped to the vault, not to everything the address holds: unlike
            // Aave's account-wide view this says nothing about their other
            // positions, and must not be summed with one that does.
            scope: AccountScope::CampaignVenue,
            gross,
            // See the module docs: no borrowing exists at this address from
            // holding shares. It is not a claim that the holder is unlevered.
            debt: Decimal::ZERO,
            denomination: Denomination::LoanToken {
                address: format!("{:#x}", asset.address),
                decimals: asset.decimals,
            },
            // A supply-only vault position has no liquidation boundary. `None`
            // means unmeasured here as everywhere, never "safe".
            health_factor: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economics::equity::AccountState;

    fn state(gross: &str) -> AccountState {
        AccountState {
            address: "0xabc".into(),
            chain_id: 1,
            block: 1,
            scope: AccountScope::CampaignVenue,
            gross: Decimal::from_str_exact(gross).expect("decimal"),
            debt: Decimal::ZERO,
            denomination: Denomination::LoanToken {
                address: "0xasset".into(),
                decimals: 6,
            },
            health_factor: None,
        }
    }

    #[test]
    fn a_vault_position_is_entirely_its_holders_equity() {
        // No borrowing exists at the holder's address from holding shares, so
        // the equity ratio is 1 and independent capital equals the position.
        let position = state("1000");
        assert_eq!(position.equity(), Decimal::from(1000));
        assert_eq!(position.equity_ratio(), Some(Decimal::ONE));
        assert_eq!(position.leverage(), Some(Decimal::ONE));
    }

    #[test]
    fn an_empty_vault_position_yields_no_ratio_rather_than_one() {
        // A rewarded address holding no shares is what forwarding looks like.
        // `equity_ratio` must refuse, so the caller reports a forwarded
        // position instead of attributing capital that is not there.
        assert_eq!(state("0").equity_ratio(), None);
    }

    #[test]
    fn a_vault_position_is_never_reported_as_safe() {
        // A supply-only vault has no liquidation boundary, but bad debt in its
        // markets shows up as a falling share price. `None` keeps it out of the
        // risk distribution entirely rather than entering it as healthy.
        let position = state("1000");
        assert_eq!(position.health_factor, None);
        assert!(!position.at_risk_below(Decimal::from(2)));
    }

    #[test]
    fn a_vault_reading_is_venue_scoped_and_not_account_wide() {
        // Aave's reader answers account-wide; this one answers about one vault.
        // Summing the two would add different quantities.
        assert_eq!(state("1").scope, AccountScope::CampaignVenue);
    }

    #[test]
    fn share_and_asset_decimals_are_independent() {
        // The live PayPal USD vault mints 18-decimal shares against a 6-decimal
        // asset. Scaling by the vault's decimals would overstate every position
        // by 1e12.
        let assets = U256::from(2_021_119_u64); // convertToAssets(1e18), 6dp
        let as_asset = scaled_to_decimal(assets, 6).expect("decimal");
        let as_share = scaled_to_decimal(assets, 18).expect("decimal");
        assert_eq!(as_asset, Decimal::from_str_exact("2.021119").expect("d"));
        assert!(as_share < Decimal::from_str_exact("0.000001").expect("d"));
    }
}
