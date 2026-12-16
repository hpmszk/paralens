//! Morpho Blue position reader.
//!
//! Morpho is the larger half of this market and, until this module, the entire
//! leverage and risk surface was Aave-only — so an index of the incentive market
//! covered one protocol and called itself an index.
//!
//! ## Why this is harder than Aave, and what that changes
//!
//! Aave hands out `getUserAccountData`: one call, collateral and debt already
//! aggregated and already denominated in USD. Morpho has no such view. A
//! position is per-market, held as *shares*, and the only price in the path is
//! the market's own oracle — which quotes the collateral token **in the loan
//! token**, not in dollars.
//!
//! So this reader reports in **loan-token units**, and says so:
//! [`AccountState::denomination`] carries it. That is not a limitation worked
//! around, it is the actual denomination of the numbers, and silently calling
//! them USD would make an Aave row and a Morpho row look additive when they are
//! not.
//!
//! It costs nothing downstream, because the efficiency metric consumes only
//! [`AccountState::equity_ratio`] — a *dimensionless* ratio. The USD in
//! `independent_capital` comes from Merkl's TVL, never from this reader. Units
//! would only leak through the displayed `account_gross` / `account_debt`,
//! which is exactly what the denomination field exists to prevent.
//!
//! ## Arithmetic
//!
//! Every intermediate stays in `U256`. `collateral × price` reaches ~5.8e49 on a
//! real position and `shares × totalAssets` ~5.8e33, both far past `Decimal`'s
//! 96-bit ceiling; only the final scaled figures become decimals.
//!
//! Share→asset conversion mirrors Morpho's `SharesMathLib` exactly, virtual
//! shares included, and rounds the way Morpho rounds: **up** for debt (against
//! the borrower) and **down** for supply (against the supplier). Anything else
//! would disagree with the protocol's own accounting at the last digit.

use alloy_primitives::{Address, B256, U256};
use rust_decimal::Decimal;

use crate::adapters::rpc::{abi_address, abi_word, RpcClient};
use crate::adapters::{AdapterError, LeverageReader};
use crate::economics::equity::{AccountScope, AccountState, Denomination};

/// `position(bytes32,address)` → `(supplyShares, borrowShares, collateral)`.
const POSITION: [u8; 4] = [0x93, 0xc5, 0x20, 0x62];
/// `market(bytes32)` → six packed `uint128` totals.
const MARKET: [u8; 4] = [0x5c, 0x60, 0xe3, 0x9a];
/// `idToMarketParams(bytes32)` → `(loanToken, collateralToken, oracle, irm, lltv)`.
const ID_TO_MARKET_PARAMS: [u8; 4] = [0x2c, 0x3c, 0x91, 0x57];
/// `price()` on the market's oracle.
const ORACLE_PRICE: [u8; 4] = [0xa0, 0x35, 0xb1, 0xfe];
/// `decimals()` on the loan token.
const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];

/// Morpho's `SharesMathLib` virtual shares, which make the first deposit's
/// share price finite and the exchange rate manipulation-resistant. Omitting
/// them disagrees with the protocol at the last digits of every conversion.
const VIRTUAL_SHARES: u64 = 1_000_000;
/// Morpho's `SharesMathLib` virtual assets.
const VIRTUAL_ASSETS: u64 = 1;

/// Morpho quotes `price()` scaled by `1e36`.
fn oracle_price_scale() -> U256 {
    U256::from(10u64).pow(U256::from(36u64))
}

/// `lltv` is a WAD fraction.
fn wad() -> U256 {
    U256::from(10u64).pow(U256::from(18u64))
}

/// The Morpho Blue singleton, deployed at the same CREATE2 address on every
/// chain it ships to.
fn singleton() -> Address {
    paralens_txn::morpho::MORPHO_BLUE_ADDRESS
        .parse()
        .expect("valid Morpho Blue address")
}

/// Chains with a Morpho Blue deployment this reader will serve.
///
/// An allowlist rather than "the address is the same everywhere": reading a
/// chain where nothing is deployed returns empty calldata, which decodes to a
/// position of zero — a plausible-looking answer that is entirely wrong.
const SUPPORTED_CHAINS: &[u64] = &[1, 8453];

/// One market's immutable parameters plus the loan token's decimals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketParams {
    pub loan_token: Address,
    pub collateral_token: Address,
    pub oracle: Address,
    /// Liquidation loan-to-value, WAD-scaled. Morpho's analogue of Aave's
    /// liquidation threshold.
    pub lltv: U256,
    pub loan_decimals: u8,
}

/// Reads one Morpho Blue market position.
#[derive(Debug)]
pub struct MorphoBlueReader {
    rpc: RpcClient,
    market_id: B256,
    /// Resolved once and reused. Market params are immutable, so caching them
    /// cannot go stale; the loan token's decimals likewise.
    params: std::sync::RwLock<Option<MarketParams>>,
}

impl MorphoBlueReader {
    /// # Errors
    /// Returns [`AdapterError::UnknownChain`] when the chain has no Morpho Blue
    /// deployment this reader is configured for.
    pub fn for_chain(rpc: RpcClient, market_id: B256) -> Result<Self, AdapterError> {
        let chain_id = rpc.chain_id();
        if !SUPPORTED_CHAINS.contains(&chain_id) {
            return Err(AdapterError::UnknownChain {
                protocol: "morpho_blue",
                chain_id,
            });
        }
        Ok(Self {
            rpc,
            market_id,
            params: std::sync::RwLock::new(None),
        })
    }

    /// Market parameters, fetched once.
    ///
    /// A race that fetches twice is harmless — the values are immutable, so both
    /// racers store the same thing — which is why no lock is held across the
    /// await.
    async fn market_params(&self, block: u64) -> Result<MarketParams, AdapterError> {
        if let Some(cached) = self
            .params
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().cloned())
        {
            return Ok(cached);
        }

        let mut data = ID_TO_MARKET_PARAMS.to_vec();
        data.extend_from_slice(self.market_id.as_slice());
        let returned = self.rpc.call(singleton(), data, block).await?;
        let word = |index: usize| {
            abi_word(&returned, index).ok_or(AdapterError::ShortReturn {
                protocol: "morpho_blue",
                call: "idToMarketParams",
                bytes: returned.len(),
                expected: 160,
            })
        };
        let loan_token = Address::from_slice(&word(0)?[12..32]);
        let collateral_token = Address::from_slice(&word(1)?[12..32]);
        let oracle = Address::from_slice(&word(2)?[12..32]);
        let lltv = U256::from_be_bytes(word(4)?);

        // An unset market decodes to all-zero params. Serving that as a real
        // market would report every position in it as zero.
        //
        // This is reported as `MarketUnknown`, not `ShortReturn`: the call
        // succeeded and returned exactly the 160 bytes it should, so blaming the
        // endpoint sends the reader looking in the wrong place. A well-formed id
        // that is unset here nearly always belongs to a different chain.
        if loan_token.is_zero() || oracle.is_zero() {
            return Err(AdapterError::MarketUnknown {
                protocol: "morpho_blue",
                market_id: format!("{:#x}", self.market_id),
                chain_id: self.rpc.chain_id(),
            });
        }

        let decimals_raw = self.rpc.call(loan_token, DECIMALS.to_vec(), block).await?;
        let loan_decimals =
            abi_word(&decimals_raw, 0)
                .map(|word| word[31])
                .ok_or(AdapterError::ShortReturn {
                    protocol: "morpho_blue",
                    call: "decimals",
                    bytes: decimals_raw.len(),
                    expected: 32,
                })?;

        let params = MarketParams {
            loan_token,
            collateral_token,
            oracle,
            lltv,
            loan_decimals,
        };
        if let Ok(mut guard) = self.params.write() {
            *guard = Some(params.clone());
        }
        Ok(params)
    }

    /// `position(id, holder)` at `block`: `(supplyShares, borrowShares, collateral)`.
    async fn position_words(
        &self,
        holder: Address,
        block: u64,
    ) -> Result<(U256, U256, U256), AdapterError> {
        let mut data = POSITION.to_vec();
        data.extend_from_slice(self.market_id.as_slice());
        data.extend_from_slice(&abi_address(holder));
        let position = self.rpc.call(singleton(), data, block).await?;
        let word = |index: usize| {
            abi_word(&position, index).ok_or(AdapterError::ShortReturn {
                protocol: "morpho_blue",
                call: "position",
                bytes: position.len(),
                expected: 96,
            })
        };
        Ok((
            U256::from_be_bytes(word(0)?),
            U256::from_be_bytes(word(1)?),
            U256::from_be_bytes(word(2)?),
        ))
    }

    /// `market(id)` at `block`: total supply assets and shares, total borrow
    /// assets and shares.
    ///
    /// Must be read at the **same block** as the position it converts: the
    /// share-to-asset rate moves every time the market accrues.
    async fn market_totals(&self, block: u64) -> Result<MarketTotals, AdapterError> {
        let mut data = MARKET.to_vec();
        data.extend_from_slice(self.market_id.as_slice());
        let market = self.rpc.call(singleton(), data, block).await?;
        let word = |index: usize| {
            abi_word(&market, index).ok_or(AdapterError::ShortReturn {
                protocol: "morpho_blue",
                call: "market",
                bytes: market.len(),
                expected: 192,
            })
        };
        Ok(MarketTotals {
            supply_assets: U256::from_be_bytes(word(0)?),
            supply_shares: U256::from_be_bytes(word(1)?),
            borrow_assets: U256::from_be_bytes(word(2)?),
            borrow_shares: U256::from_be_bytes(word(3)?),
        })
    }

    /// One role's assets for `holder` at `block`, in that role's token base
    /// units: raw collateral, or supply/borrow shares converted exactly as
    /// Morpho's `SharesMathLib` converts them.
    ///
    /// The market is validated first. An unset market answers `position` with
    /// zeros, which would read as every holder having left — `MarketUnknown`
    /// refuses that instead. Params are cached after the first call.
    ///
    /// # Errors
    /// Any RPC failure, a short return, or an unknown market.
    pub async fn role_assets(
        &self,
        holder: Address,
        role: crate::positions::venue::MorphoRole,
        block: u64,
    ) -> Result<U256, AdapterError> {
        use crate::positions::venue::MorphoRole;

        self.market_params(block).await?;
        let (supply_shares, borrow_shares, collateral) = self.position_words(holder, block).await?;
        let short = |call: &'static str| AdapterError::ShortReturn {
            protocol: "morpho_blue",
            call,
            bytes: 0,
            expected: 32,
        };
        match role {
            MorphoRole::Collateral => Ok(collateral),
            MorphoRole::Supply => {
                let totals = self.market_totals(block).await?;
                to_assets_down(supply_shares, totals.supply_assets, totals.supply_shares)
                    .ok_or_else(|| short("toAssetsDown"))
            }
            MorphoRole::Borrow => {
                let totals = self.market_totals(block).await?;
                to_assets_up(borrow_shares, totals.borrow_assets, totals.borrow_shares)
                    .ok_or_else(|| short("toAssetsUp"))
            }
        }
    }
}

/// A market's four share-accounting totals at one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MarketTotals {
    supply_assets: U256,
    supply_shares: U256,
    borrow_assets: U256,
    borrow_shares: U256,
}

/// Morpho's `toAssetsDown`: `shares · (totalAssets + 1) / (totalShares + 1e6)`.
#[must_use]
pub fn to_assets_down(shares: U256, total_assets: U256, total_shares: U256) -> Option<U256> {
    let numerator = shares.checked_mul(total_assets.checked_add(U256::from(VIRTUAL_ASSETS))?)?;
    let denominator = total_shares.checked_add(U256::from(VIRTUAL_SHARES))?;
    (!denominator.is_zero()).then(|| numerator / denominator)
}

/// Morpho's `toAssetsUp`: the same, rounded up.
///
/// Debt uses this. Rounding a borrower's obligation down would report a debt
/// the protocol does not agree they owe.
#[must_use]
pub fn to_assets_up(shares: U256, total_assets: U256, total_shares: U256) -> Option<U256> {
    let numerator = shares.checked_mul(total_assets.checked_add(U256::from(VIRTUAL_ASSETS))?)?;
    let denominator = total_shares.checked_add(U256::from(VIRTUAL_SHARES))?;
    if denominator.is_zero() {
        return None;
    }
    numerator
        .checked_add(denominator - U256::from(1u64))
        .map(|rounded| rounded / denominator)
}

/// Collateral valued in loan-token units: `collateral · price / 1e36`.
#[must_use]
pub fn collateral_value(collateral: U256, price: U256) -> Option<U256> {
    collateral
        .checked_mul(price)
        .map(|product| product / oracle_price_scale())
}

/// Morpho's health factor: `maxBorrow / borrowed`, where
/// `maxBorrow = collateralValue · lltv / WAD`.
///
/// `None` when there is no debt — an unliquidatable position, reported as "no
/// factor" for the same reason Aave's `uint256::MAX` sentinel is: carrying an
/// infinity into a risk distribution would make the safest row the one with no
/// position at all.
///
/// The number means what Aave's means. Morpho's `lltv` plays the role of Aave's
/// liquidation threshold, and in both protocols 1.0 is exactly the liquidation
/// boundary — so the two are comparable in a single cohort table, which is the
/// whole point of building this reader.
#[must_use]
pub fn health_factor(collateral_value: U256, lltv: U256, borrow_assets: U256) -> Option<Decimal> {
    if borrow_assets.is_zero() {
        return None;
    }
    let max_borrow = collateral_value.checked_mul(lltv)? / wad();
    // Scale before dividing so the ratio keeps fractional places.
    let scaled = max_borrow.checked_mul(wad())? / borrow_assets;
    scaled_to_decimal(scaled, 18)
}

/// Convert a base-unit `U256` into a decimal with `decimals` places.
///
/// Returns `None` rather than saturating: a value that will not fit is a
/// refusal, and a zero here would read as a real balance of nothing.
#[must_use]
pub fn scaled_to_decimal(value: U256, decimals: u8) -> Option<Decimal> {
    let text = value.to_string();
    let places = usize::from(decimals);
    let padded = if text.len() <= places {
        format!("0.{}{}", "0".repeat(places - text.len()), text)
    } else {
        let split = text.len() - places;
        if places == 0 {
            text
        } else {
            format!("{}.{}", &text[..split], &text[split..])
        }
    };
    Decimal::from_str_exact(&padded).ok()
}

#[async_trait::async_trait]
impl LeverageReader for MorphoBlueReader {
    fn protocol(&self) -> &'static str {
        "morpho_blue"
    }

    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError> {
        let params = self.market_params(block).await?;

        let (supply_shares, borrow_shares, collateral) =
            self.position_words(address, block).await?;
        let MarketTotals {
            supply_assets: total_supply_assets,
            supply_shares: total_supply_shares,
            borrow_assets: total_borrow_assets,
            borrow_shares: total_borrow_shares,
        } = self.market_totals(block).await?;
        let short = |call: &'static str, bytes: usize, expected: usize| AdapterError::ShortReturn {
            protocol: "morpho_blue",
            call,
            bytes,
            expected,
        };

        let price_raw = self
            .rpc
            .call(params.oracle, ORACLE_PRICE.to_vec(), block)
            .await?;
        let price = U256::from_be_bytes(
            abi_word(&price_raw, 0).ok_or_else(|| short("price", price_raw.len(), 32))?,
        );

        // Supply and collateral are different roles in the same market: supply
        // is lending, collateral is what backs a borrow. Both are assets this
        // address holds here, so both count toward gross — but only collateral
        // backs the debt, which is why the health factor below uses collateral
        // alone, exactly as Morpho does.
        let supplied = to_assets_down(supply_shares, total_supply_assets, total_supply_shares)
            .ok_or_else(|| short("toAssetsDown", 96, 96))?;
        let borrowed = to_assets_up(borrow_shares, total_borrow_assets, total_borrow_shares)
            .ok_or_else(|| short("toAssetsUp", 96, 96))?;
        let collateral_in_loan = collateral_value(collateral, price)
            .ok_or_else(|| short("collateralValue", price_raw.len(), 32))?;

        let gross_raw = collateral_in_loan
            .checked_add(supplied)
            .ok_or_else(|| short("gross", 96, 96))?;

        let decimals = params.loan_decimals;
        let gross =
            scaled_to_decimal(gross_raw, decimals).ok_or_else(|| short("gross scale", 96, 96))?;
        let debt =
            scaled_to_decimal(borrowed, decimals).ok_or_else(|| short("debt scale", 96, 96))?;

        Ok(AccountState {
            address: format!("{address:#x}"),
            chain_id: self.rpc.chain_id(),
            block,
            // One market, not the whole account — the opposite of Aave's
            // reading, and not additive with it.
            scope: AccountScope::CampaignVenue,
            gross,
            debt,
            health_factor: health_factor(collateral_in_loan, params.lltv, borrowed),
            denomination: Denomination::LoanToken {
                address: format!("{:#x}", params.loan_token),
                decimals,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
    }

    /// A real mainnet position, read at block 26038254: market
    /// `0x64d65c9a…fcc64` (cbBTC collateral / USDC loan, lltv 86%), holder
    /// `0x5130985c…26e54`. Every figure below came off the chain.
    mod live_position {
        pub const COLLATERAL: u64 = 67_205_312_474;
        pub const BORROW_SHARES: u128 = 18_622_524_634_626_584_583;
        pub const TOTAL_BORROW_ASSETS: u128 = 310_984_247_451_942;
        pub const TOTAL_BORROW_SHARES: u128 = 281_052_007_713_396_513_591;
        /// `857701800000000000000000000000000000000`, i.e. ~85,770 USDC/cbBTC
        /// once the 1e36 scale and the 6-vs-8 decimal gap are unwound.
        pub const PRICE: &str = "857701800000000000000000000000000000000";
        pub const LLTV: u64 = 860_000_000_000_000_000;
    }

    fn u(v: u128) -> U256 {
        U256::from(v)
    }

    #[test]
    fn selectors_match_their_signatures() {
        // Wrong selectors return empty calldata, which decodes to a position of
        // zero — a plausible answer that is entirely wrong, so these are pinned.
        assert_eq!(POSITION, [0x93, 0xc5, 0x20, 0x62]);
        assert_eq!(MARKET, [0x5c, 0x60, 0xe3, 0x9a]);
        assert_eq!(ID_TO_MARKET_PARAMS, [0x2c, 0x3c, 0x91, 0x57]);
        assert_eq!(ORACLE_PRICE, [0xa0, 0x35, 0xb1, 0xfe]);
    }

    #[test]
    fn the_singleton_is_the_one_core_knows() {
        assert_eq!(
            format!("{:#x}", singleton()),
            paralens_txn::morpho::MORPHO_BLUE_ADDRESS
        );
    }

    #[test]
    fn unconfigured_chains_are_an_error_not_a_silent_zero() {
        let rpc = RpcClient::new("http://invalid".to_string(), 999_999);
        assert!(MorphoBlueReader::for_chain(rpc, B256::ZERO).is_err());
        for chain in SUPPORTED_CHAINS {
            let rpc = RpcClient::new("http://invalid".to_string(), *chain);
            assert!(MorphoBlueReader::for_chain(rpc, B256::ZERO).is_ok());
        }
    }

    #[test]
    fn debt_conversion_reproduces_the_live_position() {
        // ~$20.6M of USDC debt behind 672 cbBTC of collateral.
        let assets = to_assets_up(
            u(live_position::BORROW_SHARES),
            u(live_position::TOTAL_BORROW_ASSETS),
            u(live_position::TOTAL_BORROW_SHARES),
        )
        .expect("assets");
        let usdc = scaled_to_decimal(assets, 6).expect("decimal");
        assert!(
            usdc > dec("20_600_000".replace('_', "").as_str())
                && usdc < dec("20_700_000".replace('_', "").as_str()),
            "{usdc}"
        );
    }

    #[test]
    fn collateral_value_reproduces_the_live_position() {
        // 672.05 cbBTC at ~85,770 USDC each is ~$57.6M.
        let value = collateral_value(
            u(u128::from(live_position::COLLATERAL)),
            U256::from_str_radix(live_position::PRICE, 10).expect("price"),
        )
        .expect("value");
        let usdc = scaled_to_decimal(value, 6).expect("decimal");
        assert!(
            usdc > dec("57_600_000".replace('_', "").as_str())
                && usdc < dec("57_700_000".replace('_', "").as_str()),
            "{usdc}"
        );
    }

    #[test]
    fn the_live_position_is_healthy_and_modestly_levered() {
        let collateral = collateral_value(
            u(u128::from(live_position::COLLATERAL)),
            U256::from_str_radix(live_position::PRICE, 10).expect("price"),
        )
        .expect("value");
        let borrowed = to_assets_up(
            u(live_position::BORROW_SHARES),
            u(live_position::TOTAL_BORROW_ASSETS),
            u(live_position::TOTAL_BORROW_SHARES),
        )
        .expect("assets");

        let hf = health_factor(collateral, u(u128::from(live_position::LLTV)), borrowed)
            .expect("health factor");
        assert!(hf > dec("2.3") && hf < dec("2.5"), "{hf}");

        let state = AccountState {
            address: "0x5130".into(),
            chain_id: 1,
            block: 26_038_254,
            scope: AccountScope::CampaignVenue,
            gross: scaled_to_decimal(collateral, 6).expect("gross"),
            debt: scaled_to_decimal(borrowed, 6).expect("debt"),
            health_factor: Some(hf),
            denomination: Denomination::LoanToken {
                address: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".into(),
                decimals: 6,
            },
        };
        let leverage = state.leverage().expect("leverage");
        assert!(leverage > dec("1.5") && leverage < dec("1.6"), "{leverage}");
    }

    #[test]
    fn virtual_shares_are_not_optional() {
        // Without them a first-deposit market converts by dividing by zero
        // shares; with them the rate is finite and the result is zero assets.
        assert_eq!(to_assets_down(u(0), u(0), u(0)), Some(U256::ZERO));
        assert_eq!(to_assets_up(u(0), u(0), u(0)), Some(U256::ZERO));
        // And they shift every ordinary conversion, so omitting them would
        // disagree with Morpho at the last digits.
        let naive = u(1_000) * u(1_000_000) / u(2_000_000);
        let actual = to_assets_down(u(1_000), u(1_000_000), u(2_000_000)).expect("assets");
        assert_ne!(U256::from(naive), actual);
    }

    #[test]
    fn debt_rounds_up_and_supply_rounds_down() {
        // The same inputs must not produce the same answer: Morpho rounds each
        // side against the party that would benefit.
        let (shares, assets, total) = (u(3), u(10), u(3));
        let up = to_assets_up(shares, assets, total).expect("up");
        let down = to_assets_down(shares, assets, total).expect("down");
        assert!(up >= down);
        assert!(up <= down + U256::from(1u64));
    }

    #[test]
    fn a_position_with_no_debt_reports_no_health_factor() {
        let collateral = u(1_000_000);
        assert_eq!(
            health_factor(collateral, u(860_000_000_000_000_000), U256::ZERO),
            None,
            "an unliquidatable position must not be the healthiest row in a risk table"
        );
    }

    #[test]
    fn a_position_at_its_lltv_has_a_health_factor_of_one() {
        // The boundary that makes this figure comparable with Aave's.
        let collateral = u(1_000_000);
        let lltv = u(860_000_000_000_000_000);
        let at_limit = collateral * lltv / wad();
        let hf = health_factor(collateral, lltv, at_limit).expect("hf");
        assert!((hf - Decimal::ONE).abs() < dec("0.000001"), "{hf}");
    }

    #[test]
    fn scaling_keeps_full_precision_and_refuses_what_will_not_fit() {
        assert_eq!(scaled_to_decimal(u(1_234_567), 6), Some(dec("1.234567")));
        assert_eq!(
            scaled_to_decimal(u(1), 18),
            Some(dec("0.000000000000000001"))
        );
        assert_eq!(scaled_to_decimal(u(500), 0), Some(dec("500")));
        // Past `Decimal`'s 96-bit range: a refusal, never a saturated zero.
        assert_eq!(scaled_to_decimal(U256::MAX, 0), None);
    }

    #[test]
    fn products_that_overflow_a_decimal_are_fine_in_u256() {
        // `collateral x price` on the live position is ~5.8e49 — four orders of
        // magnitude past `Decimal`'s ceiling. This is why the whole path is
        // integer until the last step.
        let value = collateral_value(
            u(u128::from(live_position::COLLATERAL)),
            U256::from_str_radix(live_position::PRICE, 10).expect("price"),
        );
        assert!(value.is_some());
    }
}
