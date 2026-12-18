//! The daily family feed: one UTC day's new contracts on a chain, grouped by
//! skeleton fingerprint (code that differs only in pushed constants), with
//! the served findings for each group.
//!
//! A feed is a view: it is rebuilt from the fact store and the findings
//! index, and records the content ids and job versions it was built from so
//! anyone can rebuild it and get the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use alloy_primitives::Address;
use paralens_facts::{Block, BlockRange, Contract, FactError, FactStore};
use paralens_jobs::{FindingsIndex, ServedJob};
use serde::{Deserialize, Serialize};

/// Bump on any change to feed output.
pub const FEED_VERSION: &str = "3";
/// Example addresses listed per group.
pub const MAX_EXAMPLES: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum FeedError {
    #[error(transparent)]
    Facts(#[from] FactError),
    #[error("invalid date {0:?}: expected YYYY-MM-DD")]
    Date(String),
    #[error("{0}")]
    Coverage(String),
    #[error("io: {0}")]
    Io(String),
}

/// A UTC calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Day {
    /// # Errors
    /// Rejects anything but a valid `YYYY-MM-DD` on or after 1970-01-01.
    pub fn parse(s: &str) -> Result<Self, FeedError> {
        let bad = || FeedError::Date(s.to_string());
        let mut parts = s.split('-');
        let (Some(y), Some(m), Some(d), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad());
        };
        if y.len() != 4 || m.len() != 2 || d.len() != 2 {
            return Err(bad());
        }
        let day = Self {
            year: y.parse().map_err(|_| bad())?,
            month: m.parse().map_err(|_| bad())?,
            day: d.parse().map_err(|_| bad())?,
        };
        let leap = (day.year % 4 == 0 && day.year % 100 != 0) || day.year % 400 == 0;
        let days_in_month = match day.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return Err(bad()),
        };
        if day.day == 0 || day.day > days_in_month || day.year < 1970 {
            return Err(bad());
        }
        Ok(day)
    }

    /// Unix time of 00:00:00 UTC (days-from-civil, Howard Hinnant).
    #[must_use]
    pub fn start_unix(self) -> u64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        u64::try_from(days * 86_400).expect("parse rejects days before 1970")
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyCount {
    pub family: String,
    pub job: String,
    pub version: String,
    pub contracts: u64,
}

/// Contracts deployed on the day that share a skeleton and, for clones,
/// the implementation they delegate to: every clone has the same skeleton,
/// so without it one group would hold every clone of every contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedGroup {
    pub skeleton: String,
    /// The implementation every member delegates to (clones only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementation: Option<Address>,
    pub deployments: u64,
    /// Distinct runtime code hashes in the group.
    pub distinct_code: u64,
    pub deployers: u64,
    pub first_block: u64,
    pub examples: Vec<Address>,
    /// Served findings about the group's members, counted per family.
    pub findings: Vec<FamilyCount>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub feed_version: String,
    pub chain_id: u64,
    pub date: String,
    /// Blocks whose timestamp falls on the day: `[start_block, end_block)`.
    pub start_block: u64,
    pub end_block: u64,
    pub deployments: u64,
    /// Contracts with empty runtime code (constructor reverted state, or
    /// selfdestructed in the constructor) are counted but not grouped.
    pub empty_code: u64,
    pub groups: Vec<FeedGroup>,
    pub served: Vec<ServedJob>,
    /// Content ids of the `contracts` partitions read.
    pub inputs: BTreeMap<String, String>,
}

fn day_range(facts: &FactStore, day: Day) -> Result<(BlockRange, Vec<BlockRange>), FeedError> {
    let start_ts = day.start_unix();
    let end_ts = start_ts + 86_400;
    let parts = facts.partitions(paralens_facts::Table::Blocks)?;
    let ds = facts.dataset();
    let read = |r: BlockRange| -> Result<Vec<Block>, FeedError> { Ok(ds.read(r)?) };
    // First partition whose last block is at or after the day's start.
    let first = parts.partition_point(|r| {
        read(*r)
            .ok()
            .and_then(|b| b.last().map(|b| b.timestamp < start_ts))
            .unwrap_or(true)
    });
    let mut start_block = None;
    let mut end_block = None;
    let mut used = Vec::new();
    let mut before_seen = false;
    let mut prev_end: Option<u64> = None;
    for r in parts.iter().skip(first) {
        if prev_end.is_some_and(|e| e != r.start) {
            return Err(FeedError::Coverage(format!(
                "the store has a gap before {r}; backfill it before building the feed for {day}"
            )));
        }
        prev_end = Some(r.end);
        let blocks = read(*r)?;
        used.push(*r);
        for b in &blocks {
            if b.timestamp < start_ts {
                before_seen = true;
            } else if b.timestamp < end_ts {
                start_block.get_or_insert(b.block_number);
            } else {
                end_block = Some(b.block_number);
                break;
            }
        }
        if end_block.is_some() {
            break;
        }
    }
    // The block just before the day may sit at the end of the partition before `first`.
    if !before_seen && first > 0 {
        if let Some(prev) = parts.get(first - 1) {
            if prev.end == used.first().map_or(u64::MAX, |r| r.start) {
                before_seen = true;
            }
        }
    }
    match (before_seen, start_block, end_block) {
        (true, Some(s), Some(e)) => Ok((BlockRange::new(s, e), used)),
        _ => Err(FeedError::Coverage(format!(
            "the fact store does not cover all of {day} (needs blocks before and after it); backfill first"
        ))),
    }
}

/// Build one day's feed.
///
/// # Errors
/// Returns [`FeedError::Coverage`] unless the store holds the whole day.
pub fn build(facts: &FactStore, index: &FindingsIndex, day: Day) -> Result<Feed, FeedError> {
    let (range, partitions) = day_range(facts, day)?;
    let mut contracts: Vec<Contract> = Vec::new();
    let mut inputs = BTreeMap::new();
    for p in &partitions {
        let Some(m) = facts.dataset().manifest("contracts", *p)? else {
            return Err(FeedError::Coverage(format!(
                "no contracts partition {p}; backfill it first"
            )));
        };
        inputs.insert(format!("contracts/{p}"), m.content_id);
        let rows: Vec<Contract> = facts.dataset().read(*p)?;
        contracts.extend(rows.into_iter().filter(|c| range.contains(c.block_number)));
    }
    contracts.sort_by_key(|c| (c.block_number, c.tx_index, c.trace_address.clone()));

    struct Acc {
        deployments: u64,
        code: BTreeSet<alloy_primitives::B256>,
        deployers: BTreeSet<Address>,
        first_block: u64,
        examples: Vec<Address>,
        members: Vec<Address>,
    }
    let mut groups: BTreeMap<(String, Option<Address>), Acc> = BTreeMap::new();
    let mut skeletons: BTreeMap<alloy_primitives::B256, (String, Option<Address>)> =
        BTreeMap::new();
    let mut empty_code = 0;
    for c in &contracts {
        if c.code.is_empty() {
            empty_code += 1;
            continue;
        }
        let key = skeletons
            .entry(c.code_hash)
            .or_insert_with(|| {
                (
                    paralens_bytecode::Fingerprint::of(&c.code)
                        .skeleton
                        .as_str()
                        .to_string(),
                    paralens_bytecode::proxy::detect(&c.code)
                        .and_then(|p| p.fixed_implementation()),
                )
            })
            .clone();
        let g = groups.entry(key).or_insert_with(|| Acc {
            deployments: 0,
            code: BTreeSet::new(),
            deployers: BTreeSet::new(),
            first_block: c.block_number,
            examples: Vec::new(),
            members: Vec::new(),
        });
        g.deployments += 1;
        g.code.insert(c.code_hash);
        g.deployers.insert(c.deployer);
        if g.examples.len() < MAX_EXAMPLES {
            g.examples.push(c.address);
        }
        g.members.push(c.address);
    }
    let mut out: Vec<FeedGroup> = groups
        .into_iter()
        .map(|((skeleton, implementation), g)| {
            let mut counts: BTreeMap<(String, String, String), BTreeSet<Address>> = BTreeMap::new();
            for a in &g.members {
                for f in index.get(facts.chain_id(), *a) {
                    counts
                        .entry((
                            f.family().as_str().to_string(),
                            f.producer().job.clone(),
                            f.producer().version.clone(),
                        ))
                        .or_default()
                        .insert(*a);
                }
            }
            FeedGroup {
                skeleton,
                implementation,
                deployments: g.deployments,
                distinct_code: g.code.len() as u64,
                deployers: g.deployers.len() as u64,
                first_block: g.first_block,
                examples: g.examples,
                findings: counts
                    .into_iter()
                    .map(|((family, job, version), set)| FamilyCount {
                        family,
                        job,
                        version,
                        contracts: set.len() as u64,
                    })
                    .collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.deployments
            .cmp(&a.deployments)
            .then_with(|| a.skeleton.cmp(&b.skeleton))
            .then_with(|| a.implementation.cmp(&b.implementation))
    });
    Ok(Feed {
        feed_version: FEED_VERSION.into(),
        chain_id: facts.chain_id(),
        date: day.to_string(),
        start_block: range.start,
        end_block: range.end,
        deployments: contracts.len() as u64,
        empty_code,
        groups: out,
        served: index.served.clone(),
        inputs,
    })
}

/// `<root>/feeds/<chain>/<date>.json`.
#[must_use]
pub fn path(root: &Path, chain_id: u64, date: &str) -> PathBuf {
    root.join("feeds")
        .join(chain_id.to_string())
        .join(format!("{date}.json"))
}

/// Write a feed as canonical JSON. Returns its content id.
///
/// # Errors
/// Returns io errors.
pub fn write(root: &Path, feed: &Feed) -> Result<String, FeedError> {
    let bytes = paralens_verify::determinism::canonical_json(feed)
        .map_err(|e| FeedError::Io(e.to_string()))?;
    let target = path(root, feed.chain_id, &feed.date);
    let dir = target.parent().expect("feed path has a parent");
    fs::create_dir_all(dir).map_err(|e| FeedError::Io(e.to_string()))?;
    let tmp = target.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, &bytes).map_err(|e| FeedError::Io(e.to_string()))?;
    fs::rename(&tmp, &target).map_err(|e| FeedError::Io(e.to_string()))?;
    Ok(paralens_verify::determinism::content_id_bytes(&bytes)
        .as_str()
        .to_string())
}

/// Read a stored feed.
///
/// # Errors
/// Returns io and parse errors; `Ok(None)` when there is none.
pub fn read(root: &Path, chain_id: u64, date: &str) -> Result<Option<Feed>, FeedError> {
    match fs::read(path(root, chain_id, date)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| FeedError::Io(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FeedError::Io(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Bytes, B256, U256};
    use paralens_facts::{Coverage, FactBatch, Table, Transaction};

    #[test]
    fn days_parse_and_convert() {
        assert_eq!(Day::parse("1970-01-01").unwrap().start_unix(), 0);
        assert_eq!(
            Day::parse("2026-12-13").unwrap().start_unix(),
            1_797_120_000
        ); // `date -u` agrees
        assert_eq!(
            Day::parse("2024-02-29").unwrap().start_unix(),
            1_709_164_800
        );
        for bad in [
            "2023-02-29",
            "2026-13-01",
            "2026-1-01",
            "26-01-01",
            "2026-01-01x",
            "1969-12-31",
        ] {
            assert!(Day::parse(bad).is_err(), "{bad}");
        }
    }

    /// Ten blocks, 12 h apart, starting at 2026-12-12 00:00 UTC: two per day.
    /// Every block deploys one contract; blocks 4 and 5 (2026-12-14) deploy
    /// two copies of a template differing only in a pushed constant, and
    /// blocks 6 and 7 (2026-12-15) two clones of different implementations.
    fn chain() -> Vec<FactBatch> {
        let t0 = Day::parse("2026-12-12").unwrap().start_unix();
        let mut out = Vec::new();
        for p in 0..5u64 {
            let range = BlockRange::new(p * 2, p * 2 + 2);
            let mut b = FactBatch::new(
                range,
                &[Table::Blocks, Table::Transactions, Table::Contracts],
                Coverage::default(),
            );
            for n in range.start..range.end {
                let hash = B256::from(U256::from(n + 1));
                b.blocks.push(Block {
                    block_number: n,
                    block_hash: hash,
                    parent_hash: B256::from(U256::from(n)),
                    timestamp: t0 + n * 43_200,
                    miner: Address::ZERO,
                    gas_used: 0,
                    gas_limit: 0,
                    base_fee_per_gas: None,
                    tx_count: 1,
                });
                let tx_hash = B256::from(U256::from(1000 + n));
                let address = Address::from_word(B256::from(U256::from(0xc0 + n)));
                b.transactions.push(Transaction {
                    block_number: n,
                    block_hash: hash,
                    tx_index: 0,
                    tx_hash,
                    from: Address::repeat_byte(0xd1),
                    to: None,
                    value: U256::ZERO,
                    input: Bytes::new(),
                    nonce: n,
                    gas_limit: 0,
                    gas_price: None,
                    tx_type: 2,
                    status: Some(true),
                    gas_used: None,
                    contract_address: Some(address),
                });
                // PUSH1 <constant> PUSH1 0 SSTORE STOP
                let constant = u8::try_from(n).unwrap();
                let code = if (4..6).contains(&n) {
                    vec![0x60, constant, 0x60, 0x00, 0x55, 0x00]
                } else if (6..8).contains(&n) {
                    // 2026-12-15: two EIP-1167 clones of different implementations.
                    let mut c = vec![0x36, 0x3d, 0x3d, 0x37, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x73];
                    c.extend([constant; 20]);
                    c.extend([
                        0x5a, 0xf4, 0x3d, 0x82, 0x80, 0x3e, 0x90, 0x3d, 0x91, 0x60, 0x2b, 0x57,
                        0xfd, 0x5b, 0xf3,
                    ]);
                    c
                } else {
                    vec![0x60, constant, 0x00]
                };
                b.contracts.push(Contract::new(
                    n,
                    hash,
                    0,
                    tx_hash,
                    Vec::new(),
                    address,
                    Address::repeat_byte(0xd1),
                    Address::repeat_byte(0xd1),
                    Bytes::from(code),
                    None,
                ));
            }
            out.push(b);
        }
        out
    }

    #[test]
    fn a_day_groups_its_deployments_by_skeleton() {
        let dir = tempfile::tempdir().unwrap();
        let store = FactStore::open(dir.path(), 1, Some(2)).unwrap();
        for b in chain() {
            store.write_batch(&b, "test").unwrap();
        }
        let index = FindingsIndex::default();
        let feed = build(&store, &index, Day::parse("2026-12-14").unwrap()).unwrap();
        assert_eq!((feed.start_block, feed.end_block), (4, 6));
        assert_eq!(feed.deployments, 2);
        assert_eq!(feed.groups.len(), 1, "same skeleton, different constant");
        assert_eq!(feed.groups[0].distinct_code, 2);
        assert_eq!(feed.groups[0].deployers, 1);

        // Rebuilding gives the same bytes.
        let a = write(dir.path(), &feed).unwrap();
        let again = build(&store, &index, Day::parse("2026-12-14").unwrap()).unwrap();
        assert_eq!(write(dir.path(), &again).unwrap(), a);
        assert_eq!(read(dir.path(), 1, "2026-12-14").unwrap().unwrap(), feed);
    }

    #[test]
    fn clones_group_by_their_implementation() {
        let dir = tempfile::tempdir().unwrap();
        let store = FactStore::open(dir.path(), 1, Some(2)).unwrap();
        for b in chain() {
            store.write_batch(&b, "test").unwrap();
        }
        let feed = build(
            &store,
            &FindingsIndex::default(),
            Day::parse("2026-12-15").unwrap(),
        )
        .unwrap();
        assert_eq!(feed.deployments, 2);
        assert_eq!(
            feed.groups.len(),
            2,
            "same skeleton, different implementations"
        );
        assert_eq!(feed.groups[0].skeleton, feed.groups[1].skeleton);
        let mut impls: Vec<_> = feed.groups.iter().map(|g| g.implementation).collect();
        impls.sort();
        assert_eq!(
            impls,
            vec![Some(Address::repeat_byte(6)), Some(Address::repeat_byte(7))]
        );
        // A group of non-clones carries no implementation, and the field is omitted.
        let other = build(
            &store,
            &FindingsIndex::default(),
            Day::parse("2026-12-14").unwrap(),
        )
        .unwrap();
        assert_eq!(other.groups[0].implementation, None);
        assert!(!serde_json::to_string(&other.groups[0])
            .unwrap()
            .contains("implementation"));
    }

    #[test]
    fn a_day_at_the_edge_of_the_store_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = FactStore::open(dir.path(), 1, Some(2)).unwrap();
        for b in chain() {
            store.write_batch(&b, "test").unwrap();
        }
        let index = FindingsIndex::default();
        // The last day has no block after it; the first has none before it.
        assert!(matches!(
            build(&store, &index, Day::parse("2026-12-16").unwrap()),
            Err(FeedError::Coverage(_))
        ));
        assert!(matches!(
            build(&store, &index, Day::parse("2026-12-12").unwrap()),
            Err(FeedError::Coverage(_))
        ));
        assert!(matches!(
            build(&store, &index, Day::parse("2027-01-01").unwrap()),
            Err(FeedError::Coverage(_))
        ));
    }
}
