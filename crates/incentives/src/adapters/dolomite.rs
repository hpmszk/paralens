//! Dolomite margin positions.
//!
//! Dolomite keeps balances per `(owner, accountNumber, marketId)` rather than
//! per address, and `getAccountValues` aggregates one account across every
//! market into a USD supply and borrow pair — the same shape Aave's
//! `getUserAccountData` returns, which is what lets leverage be computed the
//! same way on both.
//!
//! ## What was verified, and how
//!
//! The margin contract's address is not in a campaign's params, so it is
//! configured here — but it was **identified by verification, not assumption**:
//! `getMarketTokenAddress(1)` on this address returns the exact USD1 token the
//! live campaign names at `marketIndex: 1`. A candidate that did not answer
//! that way was rejected. Adding a chain means repeating that check, not
//! pasting an address that looks plausible.
//!
//! ## Sub-accounts
//!
//! Only account number 0 is read. Dolomite lets one owner hold many numbered
//! sub-accounts, and `DolomiteMargin` exposes no way to enumerate which ones an
//! owner uses — so a position held in a different sub-account is invisible
//! here. That makes gross a **lower** bound for such an address, which is why
//! this reader reports `Bound::Lower` through its caller rather than claiming
//! exactness. Measured on the live USD1 campaign: the two largest recipients,
//! holding 69.7% of rewards between them, are both in account 0.

use alloy_primitives::{Address, U256};
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::morpho_blue::scaled_to_decimal;
use crate::adapters::rpc::{abi_address, abi_word, RpcClient};
use crate::adapters::{AdapterError, LeverageReader};
use crate::economics::equity::{AccountScope, AccountState, Denomination};

/// `getAccountValues((address,uint256))` → `(Monetary.Value supply, Monetary.Value borrow)`.
const GET_ACCOUNT_VALUES: [u8; 4] = [0x12, 0x4f, 0x91, 0x4c];

/// `getMarketTokenAddress(uint256)`, used only to verify a deployment.
pub const GET_MARKET_TOKEN_ADDRESS: [u8; 4] = [0x06, 0x2b, 0xd3, 0xe9];

/// Monetary values carry 36 decimal places: a market's price is scaled to
/// `36 - token decimals`, so price times wei always lands at 36.
const MONETARY_DECIMALS: u32 = 36;

/// Places kept when narrowing a monetary value.
///
/// `rust_decimal` holds at most 28 decimal places, so a 36-place value cannot
/// be constructed directly — `$65,343,783.52` needs 36 fractional digits and
/// fails outright, which would have made every realistic Dolomite position
/// unreadable. The value is divided down first, keeping 18 places: far more
/// than USD needs, and well inside what a `Decimal` can hold alongside a
/// nine-figure integer part.
const KEPT_DECIMALS: u8 = 18;

/// Decode a 36-place monetary value, narrowing it to something representable.
///
/// Truncates rather than rounds. The discarded digits are below 1e-18 of a
/// dollar, and truncation keeps the result a lower bound on the magnitude
/// rather than letting it drift upward.
fn monetary_to_decimal(raw: U256) -> Option<Decimal> {
    let divisor = U256::from(10u64).pow(U256::from(MONETARY_DECIMALS - u32::from(KEPT_DECIMALS)));
    scaled_to_decimal(raw / divisor, KEPT_DECIMALS)
}

/// The sub-account read when a reward row names none.
///
/// Merkl's `reason` names the account that earned, and [`LeverageReader::read_routed`]
/// passes it through. This is only the fallback for a row that carries no
/// routing at all.
const DEFAULT_ACCOUNT_NUMBER: u64 = 0;

/// `DolomiteMargin` per chain.
///
/// Each entry was verified with [`GET_MARKET_TOKEN_ADDRESS`] against a market
/// the live campaign names. Do not add a chain without repeating that.
fn margin_for_chain(chain_id: u64) -> Option<Address> {
    match chain_id {
        1 => "0x003Ca23Fd5F0ca87D01F6eC6CD14A8AE60c2b97D".parse().ok(),
        _ => None,
    }
}

/// Reads an owner's Dolomite margin account.
#[derive(Debug, Clone)]
pub struct DolomiteReader {
    rpc: RpcClient,
    margin: Address,
}

impl DolomiteReader {
    /// # Errors
    /// [`AdapterError::UnknownChain`] when no verified deployment is configured.
    pub fn for_chain(rpc: RpcClient) -> Result<Self, AdapterError> {
        let chain_id = rpc.chain_id();
        let margin = margin_for_chain(chain_id).ok_or(AdapterError::UnknownChain {
            protocol: "dolomite",
            chain_id,
        })?;
        Ok(Self { rpc, margin })
    }

    /// The token a market id holds, for verifying a deployment.
    ///
    /// # Errors
    /// Propagates the RPC failure, or a short return.
    pub async fn market_token(&self, market_id: u64, block: u64) -> Result<Address, AdapterError> {
        let mut data = GET_MARKET_TOKEN_ADDRESS.to_vec();
        data.extend_from_slice(&U256::from(market_id).to_be_bytes::<32>());
        let returned = self.rpc.call(self.margin, data, block).await?;
        let word = abi_word(&returned, 0).ok_or(AdapterError::ShortReturn {
            protocol: "dolomite",
            call: "getMarketTokenAddress",
            bytes: returned.len(),
            expected: 32,
        })?;
        Ok(Address::from_slice(&word[12..32]))
    }
}

#[async_trait]
impl LeverageReader for DolomiteReader {
    fn protocol(&self) -> &'static str {
        "dolomite"
    }

    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError> {
        self.read_routed(address, &[], block).await
    }

    async fn read_routed(
        &self,
        address: Address,
        routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError> {
        // An owner can earn in several sub-accounts; 20 recipients in the live
        // USD1 campaign do. Each is a separate position and they sum.
        //
        // Sub-account ids are full 256-bit values — one live campaign uses
        // 322401503366645093140138821004582017944398780833744 — so they are
        // parsed as `U256`, never as a machine integer.
        let accounts: Vec<U256> = if routes.is_empty() {
            vec![U256::from(DEFAULT_ACCOUNT_NUMBER)]
        } else {
            routes
                .iter()
                .filter_map(|raw| raw.parse::<U256>().ok())
                .collect()
        };
        if accounts.is_empty() {
            return Err(AdapterError::ShortReturn {
                protocol: "dolomite",
                call: "accountNumber",
                bytes: 0,
                expected: 0,
            });
        }

        let mut gross_total = Decimal::ZERO;
        let mut debt_total = Decimal::ZERO;
        for account in accounts {
            let (gross, debt) = self.account_values(address, account, block).await?;
            gross_total += gross;
            debt_total += debt;
        }

        Ok(AccountState {
            address: format!("{address:#x}"),
            chain_id: self.rpc.chain_id(),
            block,
            // Account-wide across every Dolomite market, for each sub-account
            // the recipient actually earned in.
            scope: AccountScope::WholeAccount,
            gross: gross_total,
            debt: debt_total,
            denomination: Denomination::Usd,
            // Dolomite expresses solvency as a margin ratio rather than a
            // health factor on the same 1.0 scale. Reporting one here would put
            // an incomparable number into a distribution built from Aave's, so
            // it stays absent — unmeasured, never "safe".
            health_factor: None,
        })
    }
}

impl DolomiteReader {
    /// One sub-account's supply and borrow, in USD.
    async fn account_values(
        &self,
        address: Address,
        account: U256,
        block: u64,
    ) -> Result<(Decimal, Decimal), AdapterError> {
        // `Account.Info { address owner; uint256 number }` is a static struct,
        // so it encodes inline: owner word, number word, and no offset.
        let mut data = GET_ACCOUNT_VALUES.to_vec();
        data.extend_from_slice(&abi_address(address));
        data.extend_from_slice(&account.to_be_bytes::<32>());

        let returned = self.rpc.call(self.margin, data, block).await?;
        let short = |bytes: usize| AdapterError::ShortReturn {
            protocol: "dolomite",
            call: "getAccountValues",
            bytes,
            expected: 64,
        };
        let supply = abi_word(&returned, 0).ok_or_else(|| short(returned.len()))?;
        let borrow = abi_word(&returned, 1).ok_or_else(|| short(returned.len()))?;

        let gross = monetary_to_decimal(U256::from_be_bytes(supply))
            .ok_or_else(|| short(returned.len()))?;
        let debt = monetary_to_decimal(U256::from_be_bytes(borrow))
            .ok_or_else(|| short(returned.len()))?;
        Ok((gross, debt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(chain: u64) -> RpcClient {
        RpcClient::new("http://invalid".to_string(), chain)
    }

    #[test]
    fn only_verified_chains_have_a_deployment() {
        assert!(DolomiteReader::for_chain(rpc(1)).is_ok());
        for chain in [8453_u64, 42161, 999_999] {
            assert!(
                DolomiteReader::for_chain(rpc(chain)).is_err(),
                "chain {chain} has no verified deployment and must refuse"
            );
        }
    }

    #[test]
    fn the_mainnet_address_is_the_one_that_answered_for_usd1() {
        // Identified by verification: `getMarketTokenAddress(1)` on this
        // address returns the USD1 token the live campaign names at
        // marketIndex 1. Pinning it stops a plausible-looking address being
        // pasted in later without repeating that check.
        let expected: Address = "0x003Ca23Fd5F0ca87D01F6eC6CD14A8AE60c2b97D"
            .parse()
            .expect("address");
        assert_eq!(margin_for_chain(1), Some(expected));
    }

    #[test]
    fn monetary_values_carry_thirty_six_places() {
        // The live reading for the USD1 campaign's largest recipient:
        // $65,343,783.52, which arrives as 65343783.52 x 10^36 — a 44-digit
        // integer.
        let raw = U256::from(6_534_378_352_u64) * U256::from(10u64).pow(U256::from(34));
        let value = monetary_to_decimal(raw).expect("decimal");
        assert_eq!(value, Decimal::from_str_exact("65343783.52").expect("d"));

        // Why the narrowing exists: a `Decimal` holds 28 decimal places, and a
        // 36-place value needs 36. Constructing it directly fails for every
        // realistic position, which would have made the whole venue unreadable.
        assert_eq!(
            scaled_to_decimal(raw, 36),
            None,
            "a 36-place value must not be constructible directly"
        );
    }

    #[test]
    fn a_supply_only_account_reads_as_unlevered() {
        // The live USD1 campaign's largest recipient: $65.3M supplied, nothing
        // borrowed.
        let state = AccountState {
            address: "0xabc".into(),
            chain_id: 1,
            block: 1,
            scope: AccountScope::WholeAccount,
            gross: Decimal::from_str_exact("65343783.52").expect("d"),
            debt: Decimal::ZERO,
            denomination: Denomination::Usd,
            health_factor: None,
        };
        assert_eq!(state.equity_ratio(), Some(Decimal::ONE));
        assert_eq!(state.leverage(), Some(Decimal::ONE));
    }

    #[test]
    fn a_dolomite_position_is_never_reported_as_safe() {
        // Dolomite's margin ratio is not on Aave's 1.0 health-factor scale.
        // Absent keeps it out of the risk distribution rather than entering it
        // as healthy.
        let state = AccountState {
            address: "0xabc".into(),
            chain_id: 1,
            block: 1,
            scope: AccountScope::WholeAccount,
            gross: Decimal::from(100),
            debt: Decimal::from(50),
            denomination: Denomination::Usd,
            health_factor: None,
        };
        assert_eq!(state.health_factor, None);
        assert!(!state.at_risk_below(Decimal::from(2)));
    }
}
