//! Checks a batch must pass before any of it is written.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{keccak256, B256};

use crate::model::{FactBatch, Table};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{table} at block {block}: {reason}")]
pub struct ValidationError {
    pub table: &'static str,
    pub block: u64,
    pub reason: String,
}

fn fail(table: &'static str, block: u64, reason: impl Into<String>) -> ValidationError {
    ValidationError {
        table,
        block,
        reason: reason.into(),
    }
}

/// Validate a batch for its declared range.
///
/// With `blocks` present: block numbers are exactly the range, each block's
/// parent hash is the previous block's hash, and every other row names a
/// block hash from this batch. With `transactions` present: each block's
/// transaction count matches. Contracts must carry `keccak256(code)`. Without
/// trace coverage, the traces table must be empty; with it, every
/// transaction must have its root trace.
///
/// # Errors
/// Returns the first check that fails.
pub fn validate(batch: &FactBatch) -> Result<(), ValidationError> {
    let Some(range) = batch.range else {
        return Err(fail("batch", 0, "batch has no range"));
    };
    let in_range = |table: &'static str, n: u64| {
        if range.contains(n) {
            Ok(())
        } else {
            Err(fail(table, n, format!("outside the batch range {range}")))
        }
    };

    let mut hashes: BTreeMap<u64, B256> = BTreeMap::new();
    if batch.tables.contains(&Table::Blocks) {
        let expected: Vec<u64> = (range.start..range.end).collect();
        let got: Vec<u64> = batch.blocks.iter().map(|b| b.block_number).collect();
        if got != expected {
            let missing = expected.iter().find(|n| !got.contains(n)).copied();
            return Err(fail(
                "blocks",
                missing.unwrap_or(range.start),
                format!(
                    "expected blocks {range} in order, got {} rows{}",
                    got.len(),
                    missing.map_or(String::new(), |m| format!(", first missing {m}"))
                ),
            ));
        }
        for pair in batch.blocks.windows(2) {
            if pair[1].parent_hash != pair[0].block_hash {
                return Err(fail(
                    "blocks",
                    pair[1].block_number,
                    format!(
                        "parent hash {} is not block {}'s hash {}",
                        pair[1].parent_hash, pair[0].block_number, pair[0].block_hash
                    ),
                ));
            }
        }
        hashes = batch
            .blocks
            .iter()
            .map(|b| (b.block_number, b.block_hash))
            .collect();
    }
    let same_block = |table: &'static str, n: u64, hash: B256| {
        in_range(table, n)?;
        match hashes.get(&n) {
            Some(h) if *h != hash => Err(fail(
                table,
                n,
                format!("row is from block hash {hash}, the batch holds {h}"),
            )),
            _ => Ok(()),
        }
    };

    if batch.tables.contains(&Table::Transactions) {
        let mut per_block: BTreeMap<u64, u32> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for tx in &batch.transactions {
            same_block("transactions", tx.block_number, tx.block_hash)?;
            if !seen.insert((tx.block_number, tx.tx_index)) {
                return Err(fail(
                    "transactions",
                    tx.block_number,
                    format!("duplicate tx_index {}", tx.tx_index),
                ));
            }
            *per_block.entry(tx.block_number).or_default() += 1;
        }
        if batch.tables.contains(&Table::Blocks) {
            for b in &batch.blocks {
                let n = per_block.get(&b.block_number).copied().unwrap_or(0);
                if n != b.tx_count {
                    return Err(fail(
                        "transactions",
                        b.block_number,
                        format!("block has {} transactions, batch has {n}", b.tx_count),
                    ));
                }
            }
        }
    }

    if batch.tables.contains(&Table::Logs) {
        let tx_hashes: BTreeSet<B256> = batch.transactions.iter().map(|t| t.tx_hash).collect();
        let mut seen = BTreeSet::new();
        for log in &batch.logs {
            same_block("logs", log.block_number, log.block_hash)?;
            if !seen.insert((log.block_number, log.log_index)) {
                return Err(fail(
                    "logs",
                    log.block_number,
                    format!("duplicate log_index {}", log.log_index),
                ));
            }
            if batch.tables.contains(&Table::Transactions) && !tx_hashes.contains(&log.tx_hash) {
                return Err(fail(
                    "logs",
                    log.block_number,
                    format!(
                        "log {} names unknown transaction {}",
                        log.log_index, log.tx_hash
                    ),
                ));
            }
        }
    }

    if batch.tables.contains(&Table::Traces) {
        if !batch.coverage.traces && !batch.traces.is_empty() {
            return Err(fail(
                "traces",
                range.start,
                "traces present but coverage says the source has none",
            ));
        }
        for t in &batch.traces {
            same_block("traces", t.block_number, t.block_hash)?;
        }
        // Parity-style traces carry one root frame per transaction, failed
        // ones included. A traced batch missing any is incomplete: writing it
        // would commit "no contracts were created here" as an immutable fact.
        if batch.coverage.traces && batch.tables.contains(&Table::Transactions) {
            let roots: BTreeSet<B256> = batch
                .traces
                .iter()
                .filter(|t| t.trace_address.is_empty())
                .filter_map(|t| t.tx_hash)
                .collect();
            if let Some(tx) = batch
                .transactions
                .iter()
                .find(|tx| !roots.contains(&tx.tx_hash))
            {
                return Err(fail(
                    "traces",
                    tx.block_number,
                    format!(
                        "coverage claims traces but transaction {} has no root trace ({} of {} transactions traced)",
                        tx.tx_hash,
                        batch.transactions.iter().filter(|t| roots.contains(&t.tx_hash)).count(),
                        batch.transactions.len()
                    ),
                ));
            }
        }
    }

    if batch.tables.contains(&Table::Contracts) {
        let mut seen = BTreeSet::new();
        for c in &batch.contracts {
            same_block("contracts", c.block_number, c.block_hash)?;
            if keccak256(&c.code) != c.code_hash {
                return Err(fail(
                    "contracts",
                    c.block_number,
                    format!("code hash of {} does not match its code", c.address),
                ));
            }
            if !seen.insert((c.block_number, c.tx_index, c.trace_address.clone())) {
                return Err(fail(
                    "contracts",
                    c.block_number,
                    format!("duplicate creation of {}", c.address),
                ));
            }
        }
    }
    Ok(())
}
