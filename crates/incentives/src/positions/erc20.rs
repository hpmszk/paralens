//! Rebuild an ERC-20 holder's balance from `Transfer` logs.
//!
//! `ERC20LOGPROCESSOR` is the commonest Merkl campaign type — 490 of the 835
//! live opportunities surveyed — and it rewards a *held* balance, integrated
//! over time. Holding emits no transactions, so the only way to see the shape
//! of a holder's position is the transfer log of everyone who paid them.

use alloy_primitives::{Address, I256, U256};

use crate::adapters::rpc::{LogEntry, RpcClient};
use crate::adapters::AdapterError;
use crate::positions::series::BalanceChange;

/// `keccak256("Transfer(address,address,uint256)")`
pub const TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

/// [`TRANSFER_TOPIC0`] as the `0x`-prefixed hex that HyperSync filters take.
///
/// Kept beside the byte form and pinned equal to it by test, so the two cannot
/// drift — a mismatch would make the wide-range scan silently match nothing
/// while the local decoder kept working.
pub const TRANSFER_TOPIC0_HEX: &str =
    "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";

/// Signed balance changes for `holder`, from that token's transfer logs.
///
/// A transfer where the holder is both sender and receiver nets to zero and is
/// dropped — it moves no balance, and keeping it would add a step to the series
/// that no on-chain read could ever corroborate.
///
/// Logs that are not well-formed `Transfer` events are skipped: a three-topic
/// signature is required, so an ERC-721 `Transfer` (which indexes the token id
/// as a fourth topic) cannot be mistaken for a fungible amount.
#[must_use]
pub fn changes_from_logs(logs: &[LogEntry], holder: Address) -> Vec<BalanceChange> {
    let holder_topic = {
        let mut word = [0u8; 32];
        word[12..].copy_from_slice(holder.as_slice());
        word
    };

    logs.iter()
        .filter_map(|log| {
            if log.topics.len() != 3 || log.topics[0] != TRANSFER_TOPIC0 {
                return None;
            }
            let from_holder = log.topics[1] == holder_topic;
            let to_holder = log.topics[2] == holder_topic;
            if from_holder == to_holder {
                // Neither side, or a self-transfer: no net movement.
                return None;
            }

            // `value` is the first (and only) unindexed word.
            let word: [u8; 32] = log.data.get(..32)?.try_into().ok()?;
            let amount = U256::from_be_bytes(word);
            let magnitude = I256::try_from(amount).ok()?;

            Some(BalanceChange {
                block: log.block_number,
                log_index: log.log_index,
                signed: if to_holder { magnitude } else { -magnitude },
            })
        })
        .collect()
}

/// Default `eth_getLogs` span per request.
///
/// Providers cap this and disagree on the cap — Alchemy's free tier allows ten
/// blocks, others allow thousands — so the range is always walked in chunks and
/// the size is configurable via `INCENTIVES_LOG_RANGE`.
pub const DEFAULT_LOG_RANGE: u64 = 2_000;

/// The configured per-request block span.
#[must_use]
pub fn log_range_from_env() -> u64 {
    std::env::var("INCENTIVES_LOG_RANGE")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_LOG_RANGE)
}

/// Fetch every transfer touching `holder` over a block range.
///
/// Two filters per chunk, because `eth_getLogs` cannot express "topic1 **or**
/// topic2", and the range is walked in chunks because providers cap the span.
/// A partial fetch is never returned as success: a missing chunk would show up
/// downstream as a quietly wrong balance, so any failure propagates.
///
/// Results are merged unordered; ordering is imposed by
/// [`crate::positions::series::BalanceSeries::build`].
pub async fn fetch_transfer_logs(
    rpc: &RpcClient,
    token: Address,
    holder: Address,
    from_block: u64,
    to_block: u64,
) -> Result<Vec<LogEntry>, AdapterError> {
    let topic0 = format!("0x{}", hex::encode(TRANSFER_TOPIC0));
    let holder_topic = format!("0x{:0>64}", hex::encode(holder.as_slice()));
    let span = log_range_from_env();

    let mut all = Vec::new();
    let mut start = from_block;
    while start <= to_block {
        let end = start.saturating_add(span - 1).min(to_block);

        all.extend(
            rpc.get_logs(
                token,
                vec![
                    serde_json::Value::String(topic0.clone()),
                    serde_json::Value::String(holder_topic.clone()),
                ],
                start,
                end,
            )
            .await?,
        );
        all.extend(
            rpc.get_logs(
                token,
                vec![
                    serde_json::Value::String(topic0.clone()),
                    serde_json::Value::Null,
                    serde_json::Value::String(holder_topic.clone()),
                ],
                start,
                end,
            )
            .await?,
        );

        let Some(next) = end.checked_add(1) else {
            break;
        };
        start = next;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder() -> Address {
        Address::repeat_byte(0x11)
    }
    fn other() -> Address {
        Address::repeat_byte(0x22)
    }

    fn topic(address: Address) -> [u8; 32] {
        let mut word = [0u8; 32];
        word[12..].copy_from_slice(address.as_slice());
        word
    }

    fn transfer(block: u64, log_index: u32, from: Address, to: Address, value: u64) -> LogEntry {
        LogEntry {
            block_number: block,
            log_index,
            topics: vec![TRANSFER_TOPIC0, topic(from), topic(to)],
            data: U256::from(value).to_be_bytes::<32>().to_vec(),
        }
    }

    #[test]
    fn transfer_topic_matches_the_signature() {
        // A transposed byte here would silently match nothing and produce an
        // empty, flat, entirely plausible balance series.
        assert_eq!(
            hex::encode(TRANSFER_TOPIC0),
            "ddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"
        );
    }

    #[test]
    fn hex_and_byte_topics_cannot_drift() {
        assert_eq!(
            TRANSFER_TOPIC0_HEX,
            format!("0x{}", hex::encode(TRANSFER_TOPIC0))
        );
    }

    #[test]
    fn incoming_is_positive_and_outgoing_negative() {
        let logs = vec![
            transfer(10, 0, other(), holder(), 500),
            transfer(11, 0, holder(), other(), 200),
        ];
        let changes = changes_from_logs(&logs, holder());
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].signed, I256::try_from(500).expect("i256"));
        assert_eq!(changes[1].signed, I256::try_from(-200).expect("i256"));
    }

    #[test]
    fn transfers_not_touching_the_holder_are_ignored() {
        let logs = vec![transfer(10, 0, other(), Address::repeat_byte(0x33), 500)];
        assert!(changes_from_logs(&logs, holder()).is_empty());
    }

    #[test]
    fn self_transfers_move_no_balance() {
        let logs = vec![transfer(10, 0, holder(), holder(), 500)];
        assert!(changes_from_logs(&logs, holder()).is_empty());
    }

    #[test]
    fn non_transfer_and_malformed_logs_are_skipped() {
        let mut wrong_topic = transfer(10, 0, other(), holder(), 500);
        wrong_topic.topics[0] = [0xaa; 32];

        // An ERC-721 Transfer indexes the token id as a fourth topic; treating
        // it as a fungible amount would fabricate a balance.
        let mut erc721 = transfer(11, 0, other(), holder(), 1);
        erc721.topics.push([0x01; 32]);

        let mut truncated = transfer(12, 0, other(), holder(), 500);
        truncated.data.truncate(16);

        let logs = vec![wrong_topic, erc721, truncated];
        assert!(changes_from_logs(&logs, holder()).is_empty());
    }
}
