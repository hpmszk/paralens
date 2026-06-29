//! Uniswap V4 Swap event decoding → synthetic economic movements.
//!
//! V4 uses internal settlement accounting: individual swap legs do NOT produce
//! ERC-20 Transfer events.  Only the net settlement at the end emits Transfers.
//! This module decodes `Swap(bytes32,address,int128,int128,…)` events emitted
//! by the PoolManager and correlates them with the `swap()` calldata in the
//! trace tree to resolve currency0/currency1 for each pool.

use std::collections::BTreeMap;

use alloy_primitives::{Address, B256, U256};

use super::hash::keccak256 as keccak_hash;
use super::types::{AssetId, Movement, MovementOrigin, MovementSource};

/// Ethereum mainnet V4 PoolManager.
pub const V4_POOL_MANAGER: Address = Address::new([
    0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x44, 0x4c, 0x5d, 0xc7, 0x5c, 0xB3, 0x58, 0x38, 0x0D, 0x2e,
    0x3d, 0xE0, 0x8a, 0x90,
]);

/// Canonical WETH9 address on Ethereum mainnet.
/// V4 uses `Address::ZERO` as the currency for native ETH pools, but settlement
/// happens via WETH ERC-20 Transfers. We normalize V4 synthetic movements to use
/// this WETH address so they share a single lane with settlement Transfers.
pub const CANONICAL_WETH_MAINNET: Address = Address::new([
    0xC0, 0x2a, 0xaA, 0x39, 0xb2, 0x23, 0xFE, 0x8D, 0x0A, 0x0e, 0x5C, 0x4F, 0x27, 0xeA, 0xD9, 0x08,
    0x3C, 0x75, 0x6C, 0xc2,
]);

/// V4 Swap event topic0: `Swap(bytes32,address,int128,int128,uint160,uint128,int24,uint24)`.
pub const V4_SWAP_TOPIC0: [u8; 32] = [
    0x40, 0xe9, 0xce, 0xcb, 0x9f, 0x5f, 0x1f, 0x1c, 0x5b, 0x9c, 0x97, 0xde, 0xc2, 0x91, 0x7b, 0x7e,
    0xe9, 0x2e, 0x57, 0xba, 0x55, 0x63, 0x70, 0x8d, 0xac, 0xa9, 0x4d, 0xd8, 0x4a, 0xd7, 0x11, 0x2f,
];

/// `swap()` function selector on the V4 PoolManager.
/// `swap((address,address,uint24,int24,address),(bool,int256,uint160),bytes)`
const V4_SWAP_SELECTOR: [u8; 4] = [0xf3, 0xcd, 0x91, 0x4c];

/// A decoded V4 Swap event.
#[derive(Debug, Clone)]
pub struct V4SwapEvent {
    /// Pool ID (indexed topic1).
    pub pool_id: B256,
    /// Sender address (indexed topic2).
    pub sender: Address,
    /// Signed amount of currency0 (positive = flows INTO pool, negative = flows OUT).
    pub amount0: i128,
    /// Signed amount of currency1.
    pub amount1: i128,
    /// Log index in the receipt.
    pub log_index: u32,
    /// Frame index for provenance.
    pub frame_index: Option<usize>,
    /// Execution index for ordering.
    pub execution_index: u32,
}

/// Currency pair for a V4 pool, resolved from swap() calldata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V4PoolCurrencies {
    pub currency0: Address,
    pub currency1: Address,
}

/// Decode V4 Swap events from attributed logs.
pub fn decode_v4_swap_events(
    logs: &[crate::reconstruction::attribution::AttributedLog],
) -> Vec<V4SwapEvent> {
    let topic0 = B256::from(V4_SWAP_TOPIC0);
    let mut events = Vec::new();

    for log in logs {
        if log.address != V4_POOL_MANAGER {
            continue;
        }
        if log.topics.first() != Some(&topic0) {
            continue;
        }
        if log.topics.len() < 3 || log.data.len() < 64 {
            continue;
        }

        let pool_id = log.topics[1];
        let sender = Address::from_slice(&log.topics[2].as_slice()[12..]);

        // ABI decode: first 32 bytes = int128 amount0 (sign-extended to int256)
        //             next 32 bytes = int128 amount1 (sign-extended to int256)
        let amount0 = decode_int128_from_word(&log.data[0..32]);
        let amount1 = decode_int128_from_word(&log.data[32..64]);

        events.push(V4SwapEvent {
            pool_id,
            sender,
            amount0,
            amount1,
            log_index: log.log_index,
            frame_index: Some(log.frame_index),
            execution_index: log.log_index, // Use log_index as proxy for ordering
        });
    }

    events
}

/// Resolve currency pairs from normalized call frame tree.
///
/// Walks the call tree looking for calls to V4 PoolManager with the `swap()`
/// selector, and extracts `currency0`/`currency1` from the ABI-encoded PoolKey
/// in the calldata.
pub fn resolve_currencies_from_call_tree(
    root: &crate::reconstruction::trace_rpc::NormalizedCallFrame,
) -> BTreeMap<B256, V4PoolCurrencies> {
    let mut result = BTreeMap::new();
    collect_currencies(root, &mut result);
    result
}

fn collect_currencies(
    frame: &crate::reconstruction::trace_rpc::NormalizedCallFrame,
    result: &mut BTreeMap<B256, V4PoolCurrencies>,
) {
    if frame.to == Some(V4_POOL_MANAGER) {
        if let Some(ref input) = frame.input {
            if input.len() >= 4 + 9 * 32 && input[0..4] == V4_SWAP_SELECTOR {
                // ABI decode PoolKey from inline struct encoding:
                // swap((address,address,uint24,int24,address),(bool,int256,uint160),bytes)
                // PoolKey and SwapParams are all-static tuples → encoded inline.
                // bytes is dynamic → uses offset pointer.
                //
                // Layout after 4-byte selector:
                //   word 0: currency0 (address, padded to 32 bytes)
                //   word 1: currency1
                //   word 2: fee (uint24)
                //   word 3: tickSpacing (int24)
                //   word 4: hooks (address)
                //   word 5: zeroForOne (bool)
                //   word 6: amountSpecified (int256)
                //   word 7: sqrtPriceLimitX96 (uint160)
                //   word 8: offset to hookData

                let params = &input[4..];
                let currency0 = Address::from_slice(&params[12..32]);
                let currency1 = Address::from_slice(&params[44..64]);

                // Pool ID = keccak256(abi.encode(PoolKey))
                let pool_key_data = &params[0..160];
                let pool_id = B256::from(keccak_hash(pool_key_data));

                result.insert(
                    pool_id,
                    V4PoolCurrencies {
                        currency0,
                        currency1,
                    },
                );
            }
        }
    }

    for child in &frame.calls {
        collect_currencies(child, result);
    }
}

/// Synthesize economic movements from decoded V4 Swap events.
///
/// Each V4 Swap event produces two movements:
/// - For the token flowing OUT of the pool (negative amount): pool → sender
/// - For the token flowing INTO the pool (positive amount): sender → pool
///
/// Returns the synthetic movements to be appended to the economic movement list.
pub fn synthesize_v4_movements(
    events: &[V4SwapEvent],
    currencies: &BTreeMap<B256, V4PoolCurrencies>,
    tx_hash: &B256,
    base_execution_index: u32,
) -> Vec<Movement> {
    let mut movements = Vec::new();

    for (i, event) in events.iter().enumerate() {
        let Some(pair) = currencies.get(&event.pool_id) else {
            tracing::debug!(
                pool_id = ?event.pool_id,
                "V4 Swap event: currency pair not resolved, skipping synthetic movements"
            );
            continue;
        };

        let exec_idx = base_execution_index + (i as u32) * 2;

        // currency0 movement
        if event.amount0 != 0 {
            let asset = if pair.currency0 == Address::ZERO {
                // V4 uses Address::ZERO for native ETH pools, but settlement is
                // via WETH ERC-20 Transfers. Normalize to Erc20(WETH) so the
                // synthetic movements share a lane with settlement Transfers,
                // preventing duplicate lanes in the TVFG.
                AssetId::Erc20(CANONICAL_WETH_MAINNET)
            } else {
                AssetId::Erc20(pair.currency0)
            };
            let (from, to, amount) = if event.amount0 > 0 {
                // Token flows INTO pool: sender → pool
                (
                    event.sender,
                    V4_POOL_MANAGER,
                    U256::from(event.amount0 as u128),
                )
            } else {
                // Token flows OUT of pool: pool → sender
                (
                    V4_POOL_MANAGER,
                    event.sender,
                    U256::from((-event.amount0) as u128),
                )
            };
            let synthetic_key = (event.log_index * 2) as u32;
            let movement_id = super::hash::movement_id_synthetic(tx_hash.as_ref(), synthetic_key);
            movements.push(Movement {
                movement_id,
                from,
                to,
                asset,
                amount,
                execution_index: exec_idx,
                execution_caller: V4_POOL_MANAGER,
                call_depth: 7, // approximate depth for V4 internal calls
                origin: MovementOrigin::Erc20TransferLog, // reuse existing variant
                log_index: Some(event.log_index),
                trace_raw_index: None,
                frame_index: event.frame_index,
                movement_source: MovementSource::Log,
                host_trace_depth: 7,
                origin_trace: Vec::new(),
                origin_uncertain: false,
            });
        }

        // currency1 movement
        if event.amount1 != 0 {
            let asset = if pair.currency1 == Address::ZERO {
                AssetId::Erc20(CANONICAL_WETH_MAINNET)
            } else {
                AssetId::Erc20(pair.currency1)
            };
            let (from, to, amount) = if event.amount1 > 0 {
                (
                    event.sender,
                    V4_POOL_MANAGER,
                    U256::from(event.amount1 as u128),
                )
            } else {
                (
                    V4_POOL_MANAGER,
                    event.sender,
                    U256::from((-event.amount1) as u128),
                )
            };
            let synthetic_key = (event.log_index * 2 + 1) as u32;
            let movement_id = super::hash::movement_id_synthetic(tx_hash.as_ref(), synthetic_key);
            movements.push(Movement {
                movement_id,
                from,
                to,
                asset,
                amount,
                execution_index: exec_idx + 1,
                execution_caller: V4_POOL_MANAGER,
                call_depth: 7,
                origin: MovementOrigin::Erc20TransferLog,
                log_index: Some(event.log_index),
                trace_raw_index: None,
                frame_index: event.frame_index,
                movement_source: MovementSource::Log,
                host_trace_depth: 7,
                origin_trace: Vec::new(),
                origin_uncertain: false,
            });
        }
    }

    movements
}

fn decode_int128_from_word(word: &[u8]) -> i128 {
    // ABI encodes int128 as int256 (sign-extended to 32 bytes).
    // We read the last 16 bytes as a big-endian i128.
    if word.len() < 32 {
        return 0;
    }
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&word[16..32]);
    i128::from_be_bytes(bytes)
}
