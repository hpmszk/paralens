//! Wallet transaction index entries extracted from HyperSync chunks.

use hypersync_client::format::Hex;
use hypersync_client::simple_types::Transaction;
use serde::{Deserialize, Serialize};

use super::hypersync::StoredHyperSyncChunk;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletTxRef {
    pub hash: String,
    pub block_number: u64,
    pub tx_index: u32,
}

pub fn wallet_txs_from_stored_chunk(chunk: &StoredHyperSyncChunk) -> Vec<WalletTxRef> {
    wallet_txs_from_transaction_batches(&chunk.transactions)
}

pub fn wallet_txs_from_transaction_batches(batches: &[Vec<Transaction>]) -> Vec<WalletTxRef> {
    let mut out = Vec::new();
    for chunk in batches {
        for tx in chunk {
            let Some(hash) = tx.hash.as_ref() else {
                continue;
            };
            let hash = hash.encode_hex();
            let block_number = tx.block_number.map(u64::from).unwrap_or(0);
            let tx_index = tx
                .transaction_index
                .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
                .unwrap_or(0);
            out.push(WalletTxRef {
                hash,
                block_number,
                tx_index,
            });
        }
    }
    out
}

pub fn dedupe_wallet_transactions(txs: Vec<WalletTxRef>) -> Vec<WalletTxRef> {
    use std::collections::HashMap;

    let mut best: HashMap<String, WalletTxRef> = HashMap::new();
    for tx in txs {
        best.entry(tx.hash.clone())
            .and_modify(|existing| {
                if (tx.block_number, tx.tx_index) > (existing.block_number, existing.tx_index) {
                    *existing = tx.clone();
                }
            })
            .or_insert(tx);
    }
    let mut out: Vec<_> = best.into_values().collect();
    sort_wallet_transactions_recent_first(&mut out);
    out
}

pub fn sort_wallet_transactions_recent_first(txs: &mut [WalletTxRef]) {
    txs.sort_by(|a, b| {
        b.block_number
            .cmp(&a.block_number)
            .then(b.tx_index.cmp(&a.tx_index))
            .then(a.hash.cmp(&b.hash))
    });
}

pub fn unique_wallet_transaction_count(txs: &[WalletTxRef]) -> usize {
    use std::collections::HashMap;

    let mut best: HashMap<&str, (u64, u32)> = HashMap::new();
    for tx in txs {
        best.entry(tx.hash.as_str())
            .and_modify(|existing| {
                if (tx.block_number, tx.tx_index) > *existing {
                    *existing = (tx.block_number, tx.tx_index);
                }
            })
            .or_insert((tx.block_number, tx.tx_index));
    }
    best.len()
}

pub fn take_recent(mut txs: Vec<WalletTxRef>, limit: usize) -> Vec<WalletTxRef> {
    sort_wallet_transactions_recent_first(&mut txs);
    txs.truncate(limit);
    txs
}
