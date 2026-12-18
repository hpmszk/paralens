//! The tip follower: keeps the store at the chain head, handles reorgs, and
//! turns provisional blocks into immutable partitions once they are finalized.
//!
//! The follower keeps no state of its own: everything it needs is read from
//! the store at the start of each step, so it can be stopped and restarted at
//! any point.

use std::collections::BTreeMap;
use std::time::Duration;

use alloy_primitives::B256;
use paralens_facts::{BlockRange, FactBatch, FactError, FactStore, Table};
use paralens_telemetry::Registry;

use crate::source::{with_retry, Heads, Source, SourceError};

#[derive(Debug, Clone, Copy)]
pub struct FollowConfig {
    /// Blocks fetched per step, so one step never runs unbounded.
    pub max_blocks_per_step: u64,
    /// A reorg deeper than this stops the follower: something is wrong.
    pub max_reorg_depth: u64,
}

impl Default for FollowConfig {
    fn default() -> Self {
        Self {
            max_blocks_per_step: 64,
            max_reorg_depth: 128,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FollowError {
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error(transparent)]
    Store(#[from] FactError),
    #[error("finalized block {block} changed (stored {stored}, chain now {chain}); a source is wrong or finality was violated")]
    FinalityViolation {
        block: u64,
        stored: B256,
        chain: B256,
    },
    #[error("reorg deeper than {limit} blocks below block {at}")]
    ReorgTooDeep { at: u64, limit: u64 },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepReport {
    pub latest: u64,
    pub finalized: u64,
    /// Highest block held (provisional or committed) after the step.
    pub held: Option<u64>,
    pub appended: u64,
    pub reorg_depth: Option<u64>,
    pub partitions_written: Vec<BlockRange>,
}

pub struct Follower<'a> {
    source: &'a dyn Source,
    store: &'a FactStore,
    metrics: Registry,
    config: FollowConfig,
}

impl<'a> Follower<'a> {
    #[must_use]
    pub fn new(
        source: &'a dyn Source,
        store: &'a FactStore,
        metrics: Registry,
        config: FollowConfig,
    ) -> Self {
        Self {
            source,
            store,
            metrics,
            config,
        }
    }

    fn chain(&self) -> String {
        self.store.chain_id().to_string()
    }

    /// First block not yet in a committed partition.
    fn base(&self, tip: &BTreeMap<u64, B256>, heads: Heads) -> Result<u64, FactError> {
        if let Some(last) = self.store.partitions(Table::Blocks)?.last() {
            return Ok(last.end);
        }
        let anchor = tip.keys().next().copied().unwrap_or(heads.finalized);
        Ok(self.store.layout().partition_of(anchor).start)
    }

    async fn fetch_one(&self, n: u64) -> Result<FactBatch, SourceError> {
        with_retry(5, Duration::from_millis(250), || {
            self.source.fetch(BlockRange::new(n, n + 1))
        })
        .await
    }

    /// Make sure the committed block just below `base` is still canonical.
    async fn check_committed(&self, base: u64) -> Result<(), FollowError> {
        if base == 0 {
            return Ok(());
        }
        let Some(stored) = self.store.committed_hash(base - 1)? else {
            return Ok(());
        };
        let chain = self.source.block_hash(base - 1).await?;
        match chain {
            Some(chain) if chain != stored => Err(FollowError::FinalityViolation {
                block: base - 1,
                stored,
                chain,
            }),
            _ => Ok(()),
        }
    }

    /// Turn finalized partitions into immutable files.
    async fn finalize(
        &self,
        heads: Heads,
        base: &mut u64,
        report: &mut StepReport,
    ) -> Result<(), FollowError> {
        loop {
            let part = BlockRange::new(*base, *base + self.store.layout().partition_width);
            if part.last() > heads.finalized {
                return Ok(());
            }
            let tip = self.store.provisional()?;
            let held: Vec<(u64, B256)> = tip
                .range(part.start..part.end)
                .map(|(n, h)| (*n, *h))
                .collect();
            let mut batch = None;
            if held.len() as u64 == part.len() {
                // Held in full: confirm the last block is canonical, which
                // (with the hash chain checked by validation) confirms them all.
                let (last_n, last_h) = held[held.len() - 1];
                if self.source.block_hash(last_n).await? == Some(last_h) {
                    let mut merged: Option<FactBatch> = None;
                    for (n, h) in &held {
                        let b = self.store.get_provisional(*n, *h)?;
                        match merged.as_mut() {
                            Some(m) => m.extend(b),
                            None => merged = Some(b),
                        }
                    }
                    batch = merged;
                }
            }
            let batch = match batch {
                Some(b) => b,
                None => {
                    with_retry(5, Duration::from_millis(500), || self.source.fetch(part)).await?
                }
            };
            // The partition must link to the one before it.
            if part.start > 0 {
                if let (Some(prev), Some(first)) = (
                    self.store.committed_hash(part.start - 1)?,
                    batch.blocks.first(),
                ) {
                    if first.parent_hash != prev {
                        return Err(FollowError::FinalityViolation {
                            block: part.start - 1,
                            stored: prev,
                            chain: first.parent_hash,
                        });
                    }
                }
            }
            self.store
                .write_batch(&batch, &format!("follow:{}", self.source.name()))?;
            for (n, h) in tip.range(part.start..part.end) {
                self.store.remove_provisional(*n, *h)?;
            }
            self.metrics.inc(
                "paralens_partitions_written_total",
                "Immutable partitions written.",
                &[("chain", &self.chain())],
            );
            tracing::info!(partition = %part, "partition finalized");
            report.partitions_written.push(part);
            *base = part.end;
        }
    }

    /// One pass: finalize what can be finalized, then extend toward the head.
    ///
    /// # Errors
    /// Returns source and store errors, and stops on a finality violation or
    /// a reorg deeper than the configured limit.
    pub async fn step(&self) -> Result<StepReport, FollowError> {
        let heads = self.source.heads().await?;
        let mut report = StepReport {
            latest: heads.latest,
            finalized: heads.finalized,
            ..StepReport::default()
        };
        let tip = self.store.provisional()?;
        let mut base = self.base(&tip, heads)?;
        self.check_committed(base).await?;
        self.finalize(heads, &mut base, &mut report).await?;

        let mut tip = self.store.provisional()?;
        let mut next = tip.keys().next_back().map_or(base, |n| n + 1).max(base);
        while next <= heads.latest && report.appended < self.config.max_blocks_per_step {
            let batch = self.fetch_one(next).await?;
            let block = batch
                .blocks
                .first()
                .ok_or_else(|| SourceError::Invalid(format!("source returned no block {next}")))?
                .clone();
            let expected_parent = if next == 0 {
                None
            } else if let Some(h) = tip.get(&(next - 1)) {
                Some(*h)
            } else {
                self.store.committed_hash(next - 1)?
            };
            if expected_parent.is_some_and(|p| p != block.parent_hash) {
                // Reorg: walk back to the newest block we hold that is still canonical.
                let mut k = next - 1;
                loop {
                    if k < base {
                        self.check_committed(base).await?;
                        break;
                    }
                    let canonical = self.source.block_hash(k).await?;
                    match tip.get(&k) {
                        Some(stored) if Some(*stored) == canonical => break,
                        Some(stored) => {
                            self.store.remove_provisional(k, *stored)?;
                            tip.remove(&k);
                        }
                        None => {}
                    }
                    if k == 0 {
                        break;
                    }
                    k -= 1;
                    if next - 1 - k > self.config.max_reorg_depth {
                        return Err(FollowError::ReorgTooDeep {
                            at: next - 1,
                            limit: self.config.max_reorg_depth,
                        });
                    }
                }
                let depth = (next - 1).saturating_sub(k.max(base.saturating_sub(1)));
                let chain = self.chain();
                self.metrics.inc(
                    "paralens_reorgs_total",
                    "Reorgs handled.",
                    &[("chain", &chain)],
                );
                self.metrics.set(
                    "paralens_reorg_depth",
                    "Depth of the most recent reorg.",
                    &[("chain", &chain)],
                    depth as f64,
                );
                tracing::warn!(depth, at = next - 1, "reorg");
                report.reorg_depth = Some(report.reorg_depth.unwrap_or(0).max(depth));
                next = tip.keys().next_back().map_or(base, |n| n + 1).max(base);
                continue;
            }
            self.store.put_provisional(&batch)?;
            tip.insert(next, block.block_hash);
            report.appended += 1;
            next += 1;
        }

        report.held = tip.keys().next_back().copied().or(base.checked_sub(1));
        let chain = self.chain();
        let held = report.held.unwrap_or(0);
        self.metrics.set(
            "paralens_tip_lag_blocks",
            "Chain head minus the last block held.",
            &[("chain", &chain)],
            heads.latest.saturating_sub(held) as f64,
        );
        self.metrics.set(
            "paralens_finalized_lag_blocks",
            "Finalized blocks not yet in an immutable partition.",
            &[("chain", &chain)],
            (heads.finalized + 1).saturating_sub(base) as f64,
        );
        Ok(report)
    }

    /// Step forever, sleeping `interval` when caught up. Returns on the first
    /// fatal error (finality violation, deep reorg) or when `stop` resolves.
    ///
    /// # Errors
    /// Returns the fatal error.
    pub async fn run(
        &self,
        interval: Duration,
        stop: impl std::future::Future<Output = ()>,
    ) -> Result<(), FollowError> {
        tokio::pin!(stop);
        loop {
            match self.step().await {
                Ok(r) if r.appended >= self.config.max_blocks_per_step => continue,
                Ok(_) => {}
                Err(
                    e @ (FollowError::FinalityViolation { .. } | FollowError::ReorgTooDeep { .. }),
                ) => return Err(e),
                Err(e) => {
                    tracing::warn!(error = %e, "follow step failed; retrying");
                    self.metrics.inc(
                        "paralens_source_errors_total",
                        "Source calls that failed after retries.",
                        &[("chain", &self.chain()), ("source", &self.source.name())],
                    );
                }
            }
            tokio::select! {
                () = &mut stop => return Ok(()),
                () = tokio::time::sleep(interval) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, U256};
    use async_trait::async_trait;
    use paralens_facts::{Block, Coverage};
    use std::sync::Mutex;

    /// A chain of blocks with forkable history and a fixed finality depth.
    struct FakeChain {
        hashes: Mutex<Vec<B256>>,
        finality: u64,
    }

    fn hash(n: u64, salt: u64) -> B256 {
        B256::from(U256::from(n * 1_000 + salt + 1))
    }

    impl FakeChain {
        fn new(len: u64, finality: u64) -> Self {
            Self {
                hashes: Mutex::new((0..len).map(|n| hash(n, 0)).collect()),
                finality,
            }
        }
        fn grow(&self, by: u64) {
            let mut h = self.hashes.lock().unwrap();
            let start = h.len() as u64;
            h.extend((start..start + by).map(|n| hash(n, 0)));
        }
        /// Replace the last `depth` blocks with a different branch.
        fn reorg(&self, depth: u64, salt: u64) {
            let mut h = self.hashes.lock().unwrap();
            let len = h.len() as u64;
            for n in len - depth..len {
                h[n as usize] = hash(n, salt);
            }
        }
        fn block(&self, n: u64) -> Block {
            let h = self.hashes.lock().unwrap();
            Block {
                block_number: n,
                block_hash: h[n as usize],
                parent_hash: if n == 0 {
                    B256::ZERO
                } else {
                    h[n as usize - 1]
                },
                timestamp: n,
                miner: Address::ZERO,
                gas_used: 0,
                gas_limit: 0,
                base_fee_per_gas: None,
                tx_count: 0,
            }
        }
    }

    #[async_trait]
    impl Source for FakeChain {
        fn name(&self) -> String {
            "fake".into()
        }
        fn tables(&self) -> Vec<Table> {
            vec![Table::Blocks]
        }
        fn coverage(&self) -> Coverage {
            Coverage::default()
        }
        async fn chain_id(&self) -> Result<u64, SourceError> {
            Ok(1)
        }
        async fn heads(&self) -> Result<Heads, SourceError> {
            let latest = self.hashes.lock().unwrap().len() as u64 - 1;
            Ok(Heads {
                latest,
                finalized: latest.saturating_sub(self.finality),
            })
        }
        async fn block_hash(&self, n: u64) -> Result<Option<B256>, SourceError> {
            Ok(self.hashes.lock().unwrap().get(n as usize).copied())
        }
        async fn fetch(&self, range: BlockRange) -> Result<FactBatch, SourceError> {
            let mut b = FactBatch::new(range, &[Table::Blocks], Coverage::default());
            for n in range.start..range.end {
                if n as usize >= self.hashes.lock().unwrap().len() {
                    return Err(SourceError::Transport(format!("no block {n}")));
                }
                b.blocks.push(self.block(n));
            }
            Ok(b)
        }
    }

    fn setup(width: u64) -> (tempfile::TempDir, FactStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = FactStore::open(dir.path(), 1, Some(width)).unwrap();
        (dir, store)
    }

    fn held_matches_chain(store: &FactStore, chain: &FakeChain) {
        let canonical = chain.hashes.lock().unwrap().clone();
        for (n, h) in store.provisional().unwrap() {
            assert_eq!(
                canonical[n as usize], h,
                "provisional block {n} is not canonical"
            );
        }
    }

    #[tokio::test]
    async fn follows_the_head_and_finalizes_partitions() {
        let (_dir, store) = setup(4);
        let chain = FakeChain::new(10, 3); // latest 9, finalized 6
        let metrics = Registry::new();
        let f = Follower::new(&chain, &store, metrics.clone(), FollowConfig::default());

        let r = f.step().await.unwrap();
        // Starts at the partition holding the finalized head: [4, 8).
        assert_eq!(r.appended, 6, "blocks 4..=9");
        assert_eq!(r.held, Some(9));
        assert!(r.partitions_written.is_empty(), "block 7 is not final yet");
        assert_eq!(
            metrics.get("paralens_tip_lag_blocks", &[("chain", "1")]),
            Some(0.0)
        );

        chain.grow(4); // latest 13, finalized 10
        let r = f.step().await.unwrap();
        assert_eq!(r.partitions_written, vec![BlockRange::new(4, 8)]);
        assert_eq!(r.held, Some(13));
        assert_eq!(
            store.partitions(Table::Blocks).unwrap(),
            vec![BlockRange::new(4, 8)]
        );
        assert!(store.provisional().unwrap().keys().all(|n| *n >= 8));
        held_matches_chain(&store, &chain);
    }

    #[tokio::test]
    async fn handles_a_reorg_at_the_tip() {
        let (_dir, store) = setup(4);
        let chain = FakeChain::new(10, 3);
        let metrics = Registry::new();
        let f = Follower::new(&chain, &store, metrics.clone(), FollowConfig::default());
        f.step().await.unwrap();

        chain.reorg(2, 7); // blocks 8 and 9 replaced
        chain.grow(1); // and a new block 10 on the new branch
        let r = f.step().await.unwrap();
        assert_eq!(r.reorg_depth, Some(2));
        assert_eq!(r.held, Some(10));
        held_matches_chain(&store, &chain);
        assert_eq!(
            metrics.get("paralens_reorgs_total", &[("chain", "1")]),
            Some(1.0)
        );
        assert_eq!(
            metrics.get("paralens_reorg_depth", &[("chain", "1")]),
            Some(2.0)
        );
    }

    #[tokio::test]
    async fn a_changed_finalized_block_stops_the_follower() {
        let (_dir, store) = setup(4);
        let chain = FakeChain::new(14, 3); // finalized 10
        let f = Follower::new(&chain, &store, Registry::new(), FollowConfig::default());
        f.step().await.unwrap();
        assert!(
            store.partitions(Table::Blocks).unwrap().is_empty(),
            "block 11 not final yet"
        );
        chain.grow(2); // finalized 12: [8, 12) becomes final
        f.step().await.unwrap();
        assert_eq!(
            store.partitions(Table::Blocks).unwrap(),
            vec![BlockRange::new(8, 12)]
        );

        // Rewrite history that is already committed.
        chain.reorg(8, 9); // blocks 8..16 change, including committed 8..11
        let err = f.step().await.unwrap_err();
        assert!(
            matches!(err, FollowError::FinalityViolation { .. }),
            "{err}"
        );
    }

    #[tokio::test]
    async fn restarts_from_the_store_alone() {
        let (_dir, store) = setup(4);
        let chain = FakeChain::new(10, 3);
        Follower::new(&chain, &store, Registry::new(), FollowConfig::default())
            .step()
            .await
            .unwrap();
        chain.grow(6);
        // A fresh follower over the same store picks up where the last one stopped.
        let r = Follower::new(&chain, &store, Registry::new(), FollowConfig::default())
            .step()
            .await
            .unwrap();
        // [8, 12) is final now and is fetched whole, so only 12..=15 are appended.
        assert_eq!(
            r.partitions_written,
            vec![BlockRange::new(4, 8), BlockRange::new(8, 12)]
        );
        assert_eq!(r.appended, 4);
        assert_eq!(r.held, Some(15));
        assert_eq!(
            store.partitions(Table::Blocks).unwrap(),
            vec![BlockRange::new(4, 8), BlockRange::new(8, 12)]
        );
        assert!(store.chain_breaks().unwrap().is_empty());
        held_matches_chain(&store, &chain);
    }
}
