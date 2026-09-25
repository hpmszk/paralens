//! Uniswap V4 liquidity positions.
//!
//! A `UNISWAP_V4` campaign rewards liquidity, and the liquidity is not held at
//! the recipient's address — it is an NFT in the position manager. The reward
//! row says which one: `UNISWAP_V4_<poolId>_<tokenId>`. Without that the
//! position is unfindable, which is why this venue stayed unmeasured until the
//! reward `reason` was parsed rather than discarded.
//!
//! ## What was verified, and how
//!
//! The position manager's address is configured here, and was **identified by
//! verification**: `ownerOf(408011)` on it returns exactly the address Merkl
//! names as that token's recipient. A candidate that reverted `NOT_MINTED` was
//! rejected. Adding a chain means repeating that check.
//!
//! ## The one venue whose reader must price
//!
//! Every other reader answers in one unit and lets the derive layer convert. A
//! liquidity position is two-sided by construction — so much token0 and so much
//! token1 — and there is no single token to denominate it in. This reader
//! therefore takes the campaign's published prices and answers in USD. The
//! prices are Merkl's, and the caller records that in the lineage.
//!
//! ## Why debt is zero
//!
//! Providing liquidity is not borrowing: the holder deposited both sides and
//! holds a claim on them. As with vault shares, that is a statement about *this
//! position*, not about the holder, who may have borrowed elsewhere to fund it —
//! which is why independent capital stays an upper bound throughout.

use alloy_primitives::{keccak256, Address, B256, U256, U512};
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::morpho_blue::scaled_to_decimal;
use crate::adapters::rpc::{abi_word, RpcClient};
use crate::adapters::{AdapterError, LeverageReader};
use crate::economics::equity::{AccountScope, AccountState, Denomination};

/// `getPoolAndPositionInfo(uint256)` → `(PoolKey, uint256 info)`
const GET_POOL_AND_POSITION_INFO: [u8; 4] = [0x7b, 0xa0, 0x3a, 0xad];
/// `getPositionLiquidity(uint256)` → `uint128`
const GET_POSITION_LIQUIDITY: [u8; 4] = [0x1e, 0xfe, 0xed, 0x33];
/// `ownerOf(uint256)` → `address`
const OWNER_OF: [u8; 4] = [0x63, 0x52, 0x21, 0x1e];
/// `extsload(bytes32)` → `bytes32`
const EXTSLOAD: [u8; 4] = [0x1e, 0x2e, 0xae, 0xaf];

/// `PoolManager.pools` lives at storage slot 6; a pool's state is keyed
/// `keccak256(poolId ++ slot)`, and `slot0` is the first word of it.
const POOLS_SLOT: u64 = 6;

/// The largest tick Uniswap supports.
const MAX_TICK: i32 = 887_272;

fn position_manager_for_chain(chain_id: u64) -> Option<Address> {
    match chain_id {
        // Verified: ownerOf(408011) returns the address Merkl names for that
        // token. Do not add a chain without repeating that check.
        1 => "0xbD216513d74C8cf14cf4747E6AaA6420FF64ee9e".parse().ok(),
        _ => None,
    }
}

/// A token's price and decimals, as the campaign published them.
#[derive(Debug, Clone, Copy)]
pub struct PricedToken {
    pub address: Address,
    pub decimals: u8,
    pub price: Decimal,
}

/// Reads a liquidity position held as a position-manager NFT.
#[derive(Debug, Clone)]
pub struct UniswapV4Reader {
    rpc: RpcClient,
    position_manager: Address,
    pool_manager: Address,
    /// Prices for the pool's two currencies, from the campaign's opportunity.
    tokens: Vec<PricedToken>,
}

impl UniswapV4Reader {
    /// # Errors
    /// [`AdapterError::UnknownChain`] when no verified deployment is configured.
    pub fn for_chain(
        rpc: RpcClient,
        pool_manager: Address,
        tokens: Vec<PricedToken>,
    ) -> Result<Self, AdapterError> {
        let chain_id = rpc.chain_id();
        let position_manager =
            position_manager_for_chain(chain_id).ok_or(AdapterError::UnknownChain {
                protocol: "uniswap_v4",
                chain_id,
            })?;
        Ok(Self {
            rpc,
            position_manager,
            pool_manager,
            tokens,
        })
    }

    fn price_of(&self, currency: Address) -> Option<PricedToken> {
        self.tokens.iter().copied().find(|t| t.address == currency)
    }

    async fn word_at(
        &self,
        to: Address,
        selector: [u8; 4],
        argument: U256,
        index: usize,
        call: &'static str,
        block: u64,
    ) -> Result<[u8; 32], AdapterError> {
        let mut data = selector.to_vec();
        data.extend_from_slice(&argument.to_be_bytes::<32>());
        let returned = self.rpc.call(to, data, block).await?;
        abi_word(&returned, index).ok_or(AdapterError::ShortReturn {
            protocol: "uniswap_v4",
            call,
            bytes: returned.len(),
            expected: (index + 1) * 32,
        })
    }
}

/// Uniswap's `TickMath.getSqrtRatioAtTick`, as exact integer arithmetic.
///
/// Ported rather than approximated: the amounts a position holds are a function
/// of this value, and a floating-point square root would disagree with the pool
/// by enough to matter on a concentrated range.
#[must_use]
pub fn sqrt_ratio_at_tick(tick: i32) -> Option<U256> {
    if tick.abs() > MAX_TICK {
        return None;
    }
    let abs_tick = u32::try_from(tick.abs()).ok()?;

    // Each bit of the tick contributes a fixed Q128.128 multiplier.
    const FACTORS: [(u32, u128); 20] = [
        (0x1, 0xfffcb933bd6fad37aa2d162d1a594001),
        (0x2, 0xfff97272373d413259a46990580e213a),
        (0x4, 0xfff2e50f5f656932ef12357cf3c7fdcc),
        (0x8, 0xffe5caca7e10e4e61c3624eaa0941cd0),
        (0x10, 0xffcb9843d60f6159c9db58835c926644),
        (0x20, 0xff973b41fa98c081472e6896dfb254c0),
        (0x40, 0xff2ea16466c96a3843ec78b326b52861),
        (0x80, 0xfe5dee046a99a2a811c461f1969c3053),
        (0x100, 0xfcbe86c7900a88aedcffc83b479aa3a4),
        (0x200, 0xf987a7253ac413176f2b074cf7815e54),
        (0x400, 0xf3392b0822b70005940c7a398e4b70f3),
        (0x800, 0xe7159475a2c29b7443b29c7fa6e889d9),
        (0x1000, 0xd097f3bdfd2022b8845ad8f792aa5825),
        (0x2000, 0xa9f746462d870fdf8a65dc1f90e061e5),
        (0x4000, 0x70d869a156d2a1b890bb3df62baf32f7),
        (0x8000, 0x31be135f97d08fd981231505542fcfa6),
        (0x10000, 0x9aa508b5b7a84e1c677de54f3e99bc9),
        (0x20000, 0x5d6af8dedb81196699c329225ee604),
        (0x40000, 0x2216e584f5fa1ea926041bedfe98),
        (0x80000, 0x48a170391f7dc42444e8fa2),
    ];

    let mut ratio = if abs_tick & 0x1 != 0 {
        U256::from(FACTORS[0].1)
    } else {
        U256::from(1u8) << 128usize
    };
    for (bit, factor) in FACTORS.iter().skip(1) {
        if abs_tick & bit != 0 {
            ratio = (ratio * U256::from(*factor)) >> 128usize;
        }
    }
    if tick > 0 {
        ratio = U256::MAX / ratio;
    }

    // Q128.128 -> Q64.96, rounding up so the result never understates the price.
    let shifted = ratio >> 32usize;
    let remainder = ratio & ((U256::from(1u8) << 32usize) - U256::from(1u8));
    Some(if remainder.is_zero() {
        shifted
    } else {
        shifted + U256::from(1u8)
    })
}

/// `floor(a * b / denominator)` with a 512-bit intermediate.
///
/// The product genuinely exceeds 256 bits here — `liquidity << 96` reaches 224
/// and a sqrt price reaches 160 — so it cannot be computed in `U256`. Nor can
/// the division be moved earlier: on a full-range position `sqrt_upper` is
/// larger than the numerator, and dividing first truncates the whole amount to
/// zero. Widening is the only ordering that is both safe and correct.
fn mul_div(a: U256, b: U256, denominator: U256) -> U256 {
    if denominator.is_zero() {
        return U256::ZERO;
    }
    let wide = U512::from(a) * U512::from(b) / U512::from(denominator);
    // ruint offers no narrowing conversion, so the low four limbs are taken
    // directly. A quotient that does not fit is saturated rather than wrapped:
    // a wrapped amount would look like a small, plausible position.
    let limbs = wide.as_limbs();
    if limbs[4..].iter().any(|limb| *limb != 0) {
        return U256::MAX;
    }
    U256::from_limbs([limbs[0], limbs[1], limbs[2], limbs[3]])
}

/// The two amounts a position of `liquidity` holds between `lower` and `upper`
/// at the pool's current `sqrt_price`.
#[must_use]
pub fn amounts_for_liquidity(
    liquidity: u128,
    sqrt_lower: U256,
    sqrt_upper: U256,
    sqrt_price: U256,
) -> (U256, U256) {
    let q96 = U256::from(1u8) << 96usize;
    let l = U256::from(liquidity);
    let price = sqrt_price.clamp(sqrt_lower, sqrt_upper);

    // amount0 = L * Q96 * (upper - price) / (price * upper)
    let amount0 = if price >= sqrt_upper || sqrt_upper.is_zero() || price.is_zero() {
        U256::ZERO
    } else {
        mul_div(l << 96usize, sqrt_upper - price, sqrt_upper) / price
    };

    // amount1 = L * (price - lower) / Q96
    let amount1 = if price <= sqrt_lower {
        U256::ZERO
    } else {
        mul_div(l, price - sqrt_lower, q96)
    };

    (amount0, amount1)
}

/// Decode `PositionInfo`: `poolId | tickUpper | tickLower | hasSubscriber`.
fn ticks_from_info(info: U256) -> (i32, i32) {
    let signed24 = |raw: u32| -> i32 {
        let v = raw & 0x00FF_FFFF;
        if v & 0x0080_0000 != 0 {
            (v as i32) - (1 << 24)
        } else {
            v as i32
        }
    };
    let mask = U256::from(0x00FF_FFFFu32);
    let lower = signed24(((info >> 8usize) & mask).to::<u32>());
    let upper = signed24(((info >> 32usize) & mask).to::<u32>());
    (lower, upper)
}

#[async_trait]
impl LeverageReader for UniswapV4Reader {
    fn protocol(&self) -> &'static str {
        "uniswap_v4"
    }

    async fn read(&self, _address: Address, _block: u64) -> Result<AccountState, AdapterError> {
        // A liquidity position is unfindable from an address alone: the NFT id
        // is the only handle on it. Refusing here keeps an unrouted call from
        // silently reporting zero.
        Err(AdapterError::UnknownChain {
            protocol: "uniswap_v4 (no position id in the reward row)",
            chain_id: self.rpc.chain_id(),
        })
    }

    async fn read_routed(
        &self,
        address: Address,
        routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError> {
        // One provider commonly holds many positions — 14 of 27 recipients in
        // the live EDEN/USDT campaign do, one of them 21 — and they sum. Valuing
        // a single NFT of twenty-one is not a partial answer; it is a wrong one,
        // and it would pass the coverage floor while understating the position
        // by an order of magnitude.
        let ids: Vec<U256> = routes
            .iter()
            .filter_map(|raw| raw.parse::<U256>().ok())
            .collect();
        if ids.is_empty() {
            return Err(AdapterError::UnknownChain {
                protocol: "uniswap_v4 (no position id in the reward row)",
                chain_id: self.rpc.chain_id(),
            });
        }

        let mut total = Decimal::ZERO;
        for token_id in ids {
            total += self.position_value(address, token_id, block).await?;
        }

        Ok(AccountState {
            address: format!("{address:#x}"),
            chain_id: self.rpc.chain_id(),
            block,
            scope: AccountScope::CampaignVenue,
            gross: total,
            // Providing liquidity is not borrowing. See the module docs.
            debt: Decimal::ZERO,
            denomination: Denomination::Usd,
            // A liquidity position has no liquidation boundary.
            health_factor: None,
        })
    }
}

impl UniswapV4Reader {
    /// The USD value of one liquidity NFT, or zero when it is not the
    /// recipient's.
    async fn position_value(
        &self,
        address: Address,
        token_id: U256,
        block: u64,
    ) -> Result<Decimal, AdapterError> {
        // The position must belong to the address being credited. Without this
        // the reader would happily value somebody else's liquidity and attribute
        // it to this campaign's recipient.
        let owner = self
            .word_at(
                self.position_manager,
                OWNER_OF,
                token_id,
                0,
                "ownerOf",
                block,
            )
            .await?;
        if Address::from_slice(&owner[12..32]) != address {
            return Ok(Decimal::ZERO);
        }

        let mut data = GET_POOL_AND_POSITION_INFO.to_vec();
        data.extend_from_slice(&token_id.to_be_bytes::<32>());
        let returned = self.rpc.call(self.position_manager, data, block).await?;
        let short = |bytes: usize| AdapterError::ShortReturn {
            protocol: "uniswap_v4",
            call: "getPoolAndPositionInfo",
            bytes,
            expected: 192,
        };
        let currency0 = Address::from_slice(
            &abi_word(&returned, 0).ok_or_else(|| short(returned.len()))?[12..32],
        );
        let currency1 = Address::from_slice(
            &abi_word(&returned, 1).ok_or_else(|| short(returned.len()))?[12..32],
        );
        let fee = U256::from_be_bytes(abi_word(&returned, 2).ok_or_else(|| short(returned.len()))?);
        let tick_spacing =
            U256::from_be_bytes(abi_word(&returned, 3).ok_or_else(|| short(returned.len()))?);
        let hooks = Address::from_slice(
            &abi_word(&returned, 4).ok_or_else(|| short(returned.len()))?[12..32],
        );
        let info =
            U256::from_be_bytes(abi_word(&returned, 5).ok_or_else(|| short(returned.len()))?);
        let (tick_lower, tick_upper) = ticks_from_info(info);

        let liquidity_word = self
            .word_at(
                self.position_manager,
                GET_POSITION_LIQUIDITY,
                token_id,
                0,
                "getPositionLiquidity",
                block,
            )
            .await?;
        let liquidity = U256::from_be_bytes(liquidity_word).to::<u128>();

        // The pool's current price, from `PoolManager`'s state. The pool id is
        // recomputed from the key rather than taken from the reward row, so a
        // mislabelled row cannot point the read at a different pool.
        let pool_id = pool_id_of(currency0, currency1, fee, tick_spacing, hooks);
        let slot = keccak256(
            [
                pool_id.as_slice(),
                U256::from(POOLS_SLOT).to_be_bytes::<32>().as_slice(),
            ]
            .concat(),
        );
        let mut slot_call = EXTSLOAD.to_vec();
        slot_call.extend_from_slice(slot.as_slice());
        let state = self.rpc.call(self.pool_manager, slot_call, block).await?;
        let slot0 = U256::from_be_bytes(abi_word(&state, 0).ok_or(AdapterError::ShortReturn {
            protocol: "uniswap_v4",
            call: "extsload(slot0)",
            bytes: state.len(),
            expected: 32,
        })?);
        let sqrt_price = slot0 & ((U256::from(1u8) << 160usize) - U256::from(1u8));

        let (Some(sqrt_lower), Some(sqrt_upper)) = (
            sqrt_ratio_at_tick(tick_lower),
            sqrt_ratio_at_tick(tick_upper),
        ) else {
            return Err(AdapterError::ShortReturn {
                protocol: "uniswap_v4",
                call: "tickMath",
                bytes: 0,
                expected: 0,
            });
        };
        let (amount0, amount1) =
            amounts_for_liquidity(liquidity, sqrt_lower, sqrt_upper, sqrt_price);

        // Both sides valued at the campaign's published prices. A currency with
        // no published price makes the whole position unvaluable rather than
        // half-valued: reporting one leg would understate it silently.
        let (Some(t0), Some(t1)) = (self.price_of(currency0), self.price_of(currency1)) else {
            return Err(AdapterError::UnknownChain {
                protocol: "uniswap_v4 (no published price for a pool currency)",
                chain_id: self.rpc.chain_id(),
            });
        };
        let value0 = scaled_to_decimal(amount0, t0.decimals)
            .and_then(|units| units.checked_mul(t0.price))
            .unwrap_or(Decimal::ZERO);
        let value1 = scaled_to_decimal(amount1, t1.decimals)
            .and_then(|units| units.checked_mul(t1.price))
            .unwrap_or(Decimal::ZERO);

        Ok(value0 + value1)
    }
}

/// `keccak256(abi.encode(PoolKey))`, which is how V4 identifies a pool.
fn pool_id_of(
    currency0: Address,
    currency1: Address,
    fee: U256,
    tick_spacing: U256,
    hooks: Address,
) -> B256 {
    let mut encoded = Vec::with_capacity(160);
    let mut word = [0u8; 32];
    word[12..32].copy_from_slice(currency0.as_slice());
    encoded.extend_from_slice(&word);
    word = [0u8; 32];
    word[12..32].copy_from_slice(currency1.as_slice());
    encoded.extend_from_slice(&word);
    encoded.extend_from_slice(&fee.to_be_bytes::<32>());
    encoded.extend_from_slice(&tick_spacing.to_be_bytes::<32>());
    word = [0u8; 32];
    word[12..32].copy_from_slice(hooks.as_slice());
    encoded.extend_from_slice(&word);
    keccak256(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_math_matches_the_pool_at_a_live_tick() {
        // The EDEN/USDT pool reported sqrtPriceX96 19847659447952896522201 at
        // tick -304011. A price sits between its tick and the next, so the
        // ratio at that tick must be just below it and the next just above.
        let at = sqrt_ratio_at_tick(-304_011).expect("in range");
        let next = sqrt_ratio_at_tick(-304_010).expect("in range");
        let observed = U256::from_str_radix("19847659447952896522201", 10).expect("price");
        assert!(at <= observed, "{at} should be <= {observed}");
        assert!(next > observed, "{next} should be > {observed}");
    }

    #[test]
    fn tick_math_is_symmetric_around_zero() {
        let q96 = U256::from(1u8) << 96usize;
        assert_eq!(sqrt_ratio_at_tick(0), Some(q96));
        // A tick and its negation multiply back to Q96^2, within rounding.
        let up = sqrt_ratio_at_tick(100_000).expect("up");
        let down = sqrt_ratio_at_tick(-100_000).expect("down");
        let product = (up / q96) * down;
        assert!(product > q96 / U256::from(2u8) && product < q96 * U256::from(2u8));
    }

    #[test]
    fn ticks_beyond_the_maximum_are_refused_rather_than_wrapped() {
        assert_eq!(sqrt_ratio_at_tick(MAX_TICK + 1), None);
        assert_eq!(sqrt_ratio_at_tick(-MAX_TICK - 1), None);
        assert!(sqrt_ratio_at_tick(MAX_TICK).is_some());
    }

    #[test]
    fn a_live_position_reproduces_its_measured_amounts() {
        // Token #408011: liquidity 482304305052673660 over the full range, at
        // the pool's observed price. Independently computed as
        // 1,925,269.02 EDEN and 120,823.34 USDT.
        let sqrt_lower = sqrt_ratio_at_tick(-887_200).expect("lower");
        let sqrt_upper = sqrt_ratio_at_tick(887_200).expect("upper");
        let price = U256::from_str_radix("19847659447952896522201", 10).expect("price");
        let (a0, a1) =
            amounts_for_liquidity(482_304_305_052_673_660, sqrt_lower, sqrt_upper, price);

        let eden = scaled_to_decimal(a0, 18).expect("eden");
        let usdt = scaled_to_decimal(a1, 6).expect("usdt");
        assert!(
            eden > Decimal::from(1_925_000) && eden < Decimal::from(1_926_000),
            "{eden}"
        );
        assert!(
            usdt > Decimal::from(120_800) && usdt < Decimal::from(120_900),
            "{usdt}"
        );
    }

    #[test]
    fn a_position_entirely_below_its_range_holds_only_token_zero() {
        let lower = sqrt_ratio_at_tick(1_000).expect("lower");
        let upper = sqrt_ratio_at_tick(2_000).expect("upper");
        let below = sqrt_ratio_at_tick(0).expect("below");
        let (a0, a1) = amounts_for_liquidity(1_000_000_000_000, lower, upper, below);
        assert!(a0 > U256::ZERO);
        assert_eq!(a1, U256::ZERO);
    }

    #[test]
    fn a_position_entirely_above_its_range_holds_only_token_one() {
        let lower = sqrt_ratio_at_tick(1_000).expect("lower");
        let upper = sqrt_ratio_at_tick(2_000).expect("upper");
        let above = sqrt_ratio_at_tick(3_000).expect("above");
        let (a0, a1) = amounts_for_liquidity(1_000_000_000_000, lower, upper, above);
        assert_eq!(a0, U256::ZERO);
        assert!(a1 > U256::ZERO);
    }

    #[test]
    fn position_info_decodes_the_live_full_range_ticks() {
        // The live word for token #408011 carries -887200 / 887200.
        let mut info = U256::ZERO;
        let enc = |t: i32| -> U256 {
            let raw = if t < 0 {
                (t + (1 << 24)) as u32
            } else {
                t as u32
            };
            U256::from(raw)
        };
        info |= enc(-887_200) << 8usize;
        info |= enc(887_200) << 32usize;
        assert_eq!(ticks_from_info(info), (-887_200, 887_200));
    }

    #[test]
    fn only_verified_chains_have_a_position_manager() {
        assert!(position_manager_for_chain(1).is_some());
        for chain in [8453_u64, 42161, 999_999] {
            assert!(position_manager_for_chain(chain).is_none(), "chain {chain}");
        }
    }
}
