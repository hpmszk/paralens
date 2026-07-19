//! Deep wallet-activity discovery: capture-path attribution and keep-policy.
//!
//! [`wallet_activity_query`](crate::wallet_query::wallet_activity_query)
//! unions three capture paths (direct tx, indexed-log participant, trace
//! participant). This module attributes every discovered transaction to the
//! paths that matched it and applies the default keep-policy:
//!
//! * **direct** hits are always kept — they are the classic index;
//! * **trace** hits are kept when the wallet-touching trace moved native value
//!   (an internal ETH transfer is real activity; a zero-value touch is not);
//! * **log** hits are kept when the emitting contract is *registry-known* — a
//!   protocol contract or a known asset. An unknown emitter naming the wallet
//!   in a topic is overwhelmingly airdrop/spam dust, and keeping it would bury
//!   the report; it is **counted, never silently dropped** (the filtered total
//!   is a first-class line of the completeness report).
//!
//! Everything here is pure over stored HyperSync chunks — no RPC.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::U256;
use hypersync_client::format::Hex;

use crate::datastore::wallet_index::WalletTxRef;
use crate::datastore::StoredHyperSyncChunk;

/// Which capture paths matched a discovered transaction, with the facts the
/// keep-policy needs from each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveredTx {
    pub tx: WalletTxRef,
    /// `tx.from == wallet` — the wallet signed it (drives the nonce check).
    pub is_sender: bool,
    /// The sent tx's account nonce, when the chunk carried it. Fuels the
    /// nonce-slot accounting that separates EIP-7702 delegations from dropped
    /// transactions.
    pub sender_nonce: Option<u64>,
    /// `tx.to == wallet` — direct recipient.
    pub is_recipient: bool,
    /// Emitters of logs that name the wallet in an indexed topic.
    pub log_emitters: BTreeSet<String>,
    /// Any wallet-naming log carried a non-zero data word (e.g. a real
    /// ERC-20 `Transfer` amount, not a zero-value dust ping).
    pub log_nonzero_value: bool,
    /// The wallet appeared as a trace `from`/`to`.
    pub trace_participant: bool,
    /// Max native value across the wallet-touching traces.
    pub trace_value: U256,
}

impl DiscoveredTx {
    #[must_use]
    pub fn is_direct(&self) -> bool {
        self.is_sender || self.is_recipient
    }
}

/// Why a discovered transaction was kept or filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryDecision {
    /// Direct from/to hit — the classic index.
    Direct,
    /// Trace participant moving native value.
    TraceValue,
    /// Log participant with a registry-known emitter.
    RegistryLog,
    /// Log participant whose only emitters are unknown to the registry.
    FilteredUnknownEmitter,
    /// Participant hit with no value moved (zero-value trace touch, or a
    /// known emitter's zero-amount log).
    FilteredNoValue,
}

/// Per-path discovery totals — the raw material of the completeness report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct DiscoveryCounts {
    pub direct: usize,
    /// Direct sent (`tx.from == wallet`) — compared against the nonce.
    pub sent: usize,
    /// Kept via trace-participation only (not also direct).
    pub trace_only: usize,
    /// Kept via log-participation only (not also direct or trace-valued).
    pub log_only: usize,
    pub filtered_unknown_emitter: usize,
    pub filtered_no_value: usize,
}

impl DiscoveryCounts {
    #[must_use]
    pub fn kept(&self) -> usize {
        self.direct + self.trace_only + self.log_only
    }

    #[must_use]
    pub fn filtered(&self) -> usize {
        self.filtered_unknown_emitter + self.filtered_no_value
    }
}

/// Attribute every transaction in `chunk` to its capture paths for `wallet`
/// (lowercase `0x…` address). One entry per unique tx hash.
#[must_use]
pub fn discovered_from_chunk(chunk: &StoredHyperSyncChunk, wallet: &str) -> Vec<DiscoveredTx> {
    let wallet = wallet.to_ascii_lowercase();
    let wallet_topic = crate::wallet_query::address_topic(&wallet);
    let mut by_hash: BTreeMap<String, DiscoveredTx> = BTreeMap::new();

    for tx in chunk.transactions.iter().flatten() {
        let Some(hash) = tx.hash.as_ref().map(|h| h.encode_hex()) else {
            continue;
        };
        let entry = by_hash.entry(hash.clone()).or_default();
        entry.tx = WalletTxRef {
            hash,
            block_number: tx.block_number.map(u64::from).unwrap_or(0),
            tx_index: tx
                .transaction_index
                .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
                .unwrap_or(0),
        };
        if tx
            .from
            .as_ref()
            .is_some_and(|a| a.encode_hex().eq_ignore_ascii_case(&wallet))
        {
            entry.is_sender = true;
            entry.sender_nonce = tx.nonce.as_ref().map(|n| {
                n.as_ref()
                    .iter()
                    .fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
            });
        }
        if tx
            .to
            .as_ref()
            .is_some_and(|a| a.encode_hex().eq_ignore_ascii_case(&wallet))
        {
            entry.is_recipient = true;
        }
    }

    for log in chunk.logs.iter().flatten() {
        let names_wallet = log
            .topics
            .iter()
            .skip(1)
            .flatten()
            .any(|t| t.encode_hex().eq_ignore_ascii_case(&wallet_topic));
        if !names_wallet {
            continue;
        }
        let Some(hash) = log.transaction_hash.as_ref().map(|h| h.encode_hex()) else {
            continue;
        };
        // JoinAll can attach sibling logs of txs discovered via other paths;
        // only logs naming the wallet reach here, but their tx may be missing
        // from `transactions` metadata only in malformed chunks — skip those.
        let Some(entry) = by_hash.get_mut(&hash) else {
            continue;
        };
        if let Some(address) = log.address.as_ref() {
            entry
                .log_emitters
                .insert(address.encode_hex().to_ascii_lowercase());
        }
        if log
            .data
            .as_ref()
            .is_some_and(|d| d.as_ref().iter().any(|b| *b != 0))
        {
            entry.log_nonzero_value = true;
        }
    }

    for trace in chunk.traces.iter().flatten() {
        let touches = trace
            .from
            .as_ref()
            .is_some_and(|a| a.encode_hex().eq_ignore_ascii_case(&wallet))
            || trace
                .to
                .as_ref()
                .is_some_and(|a| a.encode_hex().eq_ignore_ascii_case(&wallet));
        if !touches {
            continue;
        }
        let Some(hash) = trace.transaction_hash.as_ref().map(|h| h.encode_hex()) else {
            continue;
        };
        let Some(entry) = by_hash.get_mut(&hash) else {
            continue;
        };
        entry.trace_participant = true;
        if let Some(value) = trace.value.as_ref() {
            let value = U256::try_from_be_slice(value.as_ref()).unwrap_or(U256::ZERO);
            if value > entry.trace_value {
                entry.trace_value = value;
            }
        }
    }

    by_hash.into_values().collect()
}

/// The default keep-policy (see module docs). `registry_addresses` is the set
/// of lowercase registry-known contract/asset addresses.
#[must_use]
pub fn discovery_decision(
    tx: &DiscoveredTx,
    registry_addresses: &BTreeSet<String>,
) -> DiscoveryDecision {
    if tx.is_direct() {
        return DiscoveryDecision::Direct;
    }
    if tx.trace_participant && tx.trace_value > U256::ZERO {
        return DiscoveryDecision::TraceValue;
    }
    let known_emitter = tx
        .log_emitters
        .iter()
        .any(|e| registry_addresses.contains(e));
    if known_emitter {
        if tx.log_nonzero_value {
            return DiscoveryDecision::RegistryLog;
        }
        return DiscoveryDecision::FilteredNoValue;
    }
    if !tx.log_emitters.is_empty() {
        return DiscoveryDecision::FilteredUnknownEmitter;
    }
    // Trace-only touch that moved nothing.
    DiscoveryDecision::FilteredNoValue
}

/// One chunk's policy outcome: kept tx refs, per-path totals, and the sent-tx
/// nonces for slot accounting.
#[derive(Debug, Clone, Default)]
pub struct PolicyOutcome {
    pub kept: Vec<WalletTxRef>,
    pub counts: DiscoveryCounts,
    /// Nonces of the discovered sent txs (where the chunk carried them).
    pub sent_nonces: Vec<u64>,
}

/// Apply the keep-policy to a discovered set: returns the kept tx refs and the
/// per-path totals. Filtered transactions are only ever dropped *with a count*
/// — the completeness report always states how many and why.
#[must_use]
pub fn apply_discovery_policy(
    discovered: &[DiscoveredTx],
    registry_addresses: &BTreeSet<String>,
) -> PolicyOutcome {
    let mut kept = Vec::new();
    let mut counts = DiscoveryCounts::default();
    let mut sent_nonces = Vec::new();
    for tx in discovered {
        if tx.is_sender {
            counts.sent += 1;
            if let Some(nonce) = tx.sender_nonce {
                sent_nonces.push(nonce);
            }
        }
        match discovery_decision(tx, registry_addresses) {
            DiscoveryDecision::Direct => {
                counts.direct += 1;
                kept.push(tx.tx.clone());
            }
            DiscoveryDecision::TraceValue => {
                counts.trace_only += 1;
                kept.push(tx.tx.clone());
            }
            DiscoveryDecision::RegistryLog => {
                counts.log_only += 1;
                kept.push(tx.tx.clone());
            }
            DiscoveryDecision::FilteredUnknownEmitter => {
                counts.filtered_unknown_emitter += 1;
            }
            DiscoveryDecision::FilteredNoValue => {
                counts.filtered_no_value += 1;
            }
        }
    }
    PolicyOutcome {
        kept,
        counts,
        sent_nonces,
    }
}

/// Merge per-chunk discovery counts (a stream produces one per chunk).
pub fn merge_counts(total: &mut DiscoveryCounts, chunk: DiscoveryCounts) {
    total.direct += chunk.direct;
    total.sent += chunk.sent;
    total.trace_only += chunk.trace_only;
    total.log_only += chunk.log_only;
    total.filtered_unknown_emitter += chunk.filtered_unknown_emitter;
    total.filtered_no_value += chunk.filtered_no_value;
}

#[cfg(test)]
mod tests {
    use super::*;
    use hypersync_client::format::{Address, Hash, LogArgument};
    use hypersync_client::simple_types::{Log, Trace, Transaction};

    const WALLET: &str = "0x1111111111111111111111111111111111111111";
    const ROUTER: &str = "0x2222222222222222222222222222222222222222";
    const KNOWN_TOKEN: &str = "0x3333333333333333333333333333333333333333";
    const SPAM_TOKEN: &str = "0x4444444444444444444444444444444444444444";

    fn hex_bytes(hex: &str) -> Vec<u8> {
        let h = hex.trim_start_matches("0x");
        (0..h.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
            .collect()
    }

    fn addr(hex: &str) -> Address {
        let bytes: [u8; 20] = hex_bytes(hex).try_into().unwrap();
        bytes.into()
    }

    fn hash(byte: u8) -> Hash {
        [byte; 32].into()
    }

    fn topic32(hex: &str) -> LogArgument {
        let bytes: [u8; 32] = hex_bytes(hex).try_into().unwrap();
        bytes.into()
    }

    fn tx(tx_hash: u8, from: &str, to: &str, block: u64) -> Transaction {
        Transaction {
            hash: Some(hash(tx_hash)),
            from: Some(addr(from)),
            to: Some(addr(to)),
            block_number: Some(block.into()),
            transaction_index: Some(0u64.into()),
            ..Default::default()
        }
    }

    fn transfer_log(tx_hash: u8, emitter: &str, to_topic: &str, amount: u8) -> Log {
        let mut log = Log {
            transaction_hash: Some(hash(tx_hash)),
            address: Some(addr(emitter)),
            data: Some(vec![0u8, 0, amount].into()),
            ..Default::default()
        };
        log.topics.push(Some([0xdd; 32].into())); // Transfer topic0 (any)
        log.topics.push(Some([0x00; 32].into())); // from
        log.topics
            .push(Some(topic32(&crate::wallet_query::address_topic(to_topic))));
        log
    }

    fn eth_trace(tx_hash: u8, to: &str, value: u8) -> Trace {
        Trace {
            transaction_hash: Some(hash(tx_hash)),
            from: Some(addr(ROUTER)),
            to: Some(addr(to)),
            value: Some(vec![value].into()),
            ..Default::default()
        }
    }

    fn chunk(txs: Vec<Transaction>, logs: Vec<Log>, traces: Vec<Trace>) -> StoredHyperSyncChunk {
        StoredHyperSyncChunk {
            schema_version: 2,
            archive_height: None,
            next_block: 0,
            total_execution_time: 0,
            blocks: Vec::new(),
            transactions: vec![txs],
            logs: vec![logs],
            traces: vec![traces],
        }
    }

    fn registry() -> BTreeSet<String> {
        BTreeSet::from([KNOWN_TOKEN.to_string()])
    }

    #[test]
    fn direct_txs_are_always_kept_and_sent_counted() {
        let c = chunk(
            vec![tx(1, WALLET, ROUTER, 10), tx(2, ROUTER, WALLET, 11)],
            Vec::new(),
            Vec::new(),
        );
        let discovered = discovered_from_chunk(&c, WALLET);
        let PolicyOutcome { kept, counts, .. } = apply_discovery_policy(&discovered, &registry());
        assert_eq!(kept.len(), 2);
        assert_eq!(counts.direct, 2);
        assert_eq!(counts.sent, 1, "only the wallet-signed tx counts as sent");
        assert_eq!(counts.filtered(), 0);
    }

    #[test]
    fn known_token_transfer_to_wallet_is_kept_spam_is_filtered_with_a_count() {
        // Router-signed tx: wallet is only a Transfer.to topic participant.
        let c = chunk(
            vec![tx(3, ROUTER, ROUTER, 12), tx(4, ROUTER, ROUTER, 13)],
            vec![
                transfer_log(3, KNOWN_TOKEN, WALLET, 42),
                transfer_log(4, SPAM_TOKEN, WALLET, 42),
            ],
            Vec::new(),
        );
        let discovered = discovered_from_chunk(&c, WALLET);
        let PolicyOutcome { kept, counts, .. } = apply_discovery_policy(&discovered, &registry());
        assert_eq!(kept.len(), 1, "known-token transfer kept, spam filtered");
        assert_eq!(kept[0].block_number, 12);
        assert_eq!(counts.log_only, 1);
        assert_eq!(
            counts.filtered_unknown_emitter, 1,
            "spam is counted, never silent"
        );
    }

    #[test]
    fn zero_amount_known_log_is_filtered_as_no_value() {
        let c = chunk(
            vec![tx(5, ROUTER, ROUTER, 14)],
            vec![transfer_log(5, KNOWN_TOKEN, WALLET, 0)],
            Vec::new(),
        );
        let discovered = discovered_from_chunk(&c, WALLET);
        let PolicyOutcome { kept, counts, .. } = apply_discovery_policy(&discovered, &registry());
        assert!(kept.is_empty());
        assert_eq!(counts.filtered_no_value, 1);
    }

    #[test]
    fn internal_eth_transfer_is_kept_zero_value_touch_is_not() {
        let c = chunk(
            vec![tx(6, ROUTER, ROUTER, 15), tx(7, ROUTER, ROUTER, 16)],
            Vec::new(),
            vec![eth_trace(6, WALLET, 9), eth_trace(7, WALLET, 0)],
        );
        let discovered = discovered_from_chunk(&c, WALLET);
        let PolicyOutcome { kept, counts, .. } = apply_discovery_policy(&discovered, &registry());
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].block_number, 15);
        assert_eq!(counts.trace_only, 1);
        assert_eq!(counts.filtered_no_value, 1);
    }

    #[test]
    fn direct_hit_wins_over_participant_paths() {
        // Wallet signed the tx AND is named in a spam log — direct wins,
        // nothing is filtered.
        let c = chunk(
            vec![tx(8, WALLET, ROUTER, 17)],
            vec![transfer_log(8, SPAM_TOKEN, WALLET, 1)],
            Vec::new(),
        );
        let discovered = discovered_from_chunk(&c, WALLET);
        let PolicyOutcome { kept, counts, .. } = apply_discovery_policy(&discovered, &registry());
        assert_eq!(kept.len(), 1);
        assert_eq!(counts.direct, 1);
        assert_eq!(counts.filtered(), 0);
    }
}
