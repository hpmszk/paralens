//! Offline fixtures.
//!
//! Mirrors [`paralens_txn::FixtureProvider`]: one directory serves one campaign,
//! every file is committed, and a mislabeled fixture fails loudly rather than
//! quietly analyzing the wrong thing. This is what lets the campaign suite run
//! with zero network and zero environment variables, the same property that
//! makes the core corpus worth trusting.

use std::path::{Path, PathBuf};

use alloy_primitives::Address;
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::AdapterError;
use crate::determinism::content_id_bytes;
use crate::economics::equity::{AccountScope, AccountState, Denomination};
use crate::merkl::client::{MerklClient, MerklError, RewardSet, RootInfo, Snapshot};
use crate::merkl::model::{CampaignRow, OpportunityRow, RewardRow, TvlRecord};
use crate::run::derive::ChainAccess;

/// Frozen Merkl responses for one campaign.
pub const MERKL_FILE: &str = "merkl.json";
/// Frozen chain reads for one campaign.
pub const STATE_FILE: &str = "state.json";

#[derive(Debug, serde::Deserialize)]
pub struct RootFixture {
    #[serde(default)]
    pub root: String,
    pub end_of_dispute_period: i64,
}

#[derive(Debug, serde::Deserialize)]
pub struct MerklFixture {
    /// The live root at the time the fixture was recorded. Pins the accrual
    /// cutoff verify mode integrates to.
    pub root: Option<RootFixture>,
    pub campaign: CampaignRow,
    pub opportunity: OpportunityRow,
    #[serde(default)]
    pub siblings: Vec<CampaignRow>,
    #[serde(default)]
    pub tvl_records: Vec<TvlRecord>,
    pub rewards: RewardsFixture,
}

#[derive(Debug, serde::Deserialize)]
pub struct RewardsFixture {
    #[serde(default)]
    pub rows: Vec<RewardRow>,
    /// Whether the recipient list is the whole set. A fixture can pin the
    /// truncated case deliberately.
    pub complete: bool,
}

/// Serves committed Merkl responses from a directory.
#[derive(Debug)]
pub struct FixtureMerklClient {
    dir: PathBuf,
}

impl FixtureMerklClient {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn read(&self) -> Result<(MerklFixture, crate::determinism::ContentId), MerklError> {
        let path: &Path = &self.dir.join(MERKL_FILE);
        let bytes = std::fs::read(path).map_err(|error| MerklError::Decode {
            url: path.display().to_string(),
            detail: format!("fixture read: {error}"),
        })?;
        let fixture = serde_json::from_slice(&bytes).map_err(|error| MerklError::Decode {
            url: path.display().to_string(),
            detail: format!("fixture parse: {error}"),
        })?;
        Ok((fixture, content_id_bytes(&bytes)))
    }
}

#[async_trait]
impl MerklClient for FixtureMerklClient {
    async fn live_root(&self, _chain_id: u64) -> Result<Snapshot<RootInfo>, MerklError> {
        let (fixture, id) = self.read()?;
        let root = fixture.root.ok_or_else(|| MerklError::Decode {
            url: self.dir.join(MERKL_FILE).display().to_string(),
            detail: "fixture commits no root; verify mode needs one to pin the \
                     accrual cutoff"
                .to_string(),
        })?;
        Ok(Snapshot::new(
            RootInfo {
                root: root.root,
                end_of_dispute_period: root.end_of_dispute_period,
            },
            id,
        ))
    }

    async fn campaign_by_id(&self, campaign_id: &str) -> Result<Snapshot<CampaignRow>, MerklError> {
        let (fixture, id) = self.read()?;
        // Identity validation: one directory holds one campaign, and asking for
        // a different one must fail rather than silently return this one.
        if !fixture
            .campaign
            .campaign_id
            .eq_ignore_ascii_case(campaign_id)
        {
            return Err(MerklError::CampaignIdentityMismatch {
                requested: campaign_id.to_string(),
                returned: fixture.campaign.campaign_id,
            });
        }
        Ok(Snapshot::new(fixture.campaign, id))
    }

    async fn campaigns_for_opportunity(
        &self,
        _opportunity_id: &str,
    ) -> Result<Snapshot<Vec<CampaignRow>>, MerklError> {
        let (fixture, id) = self.read()?;
        let mut all = vec![fixture.campaign];
        all.extend(fixture.siblings);
        Ok(Snapshot::new(all, id))
    }

    async fn opportunity(
        &self,
        _opportunity_id: &str,
    ) -> Result<Snapshot<OpportunityRow>, MerklError> {
        let (fixture, id) = self.read()?;
        Ok(Snapshot::new(fixture.opportunity, id))
    }

    async fn tvl_records(
        &self,
        _opportunity_id: &str,
    ) -> Result<Snapshot<Vec<TvlRecord>>, MerklError> {
        let (fixture, id) = self.read()?;
        Ok(Snapshot::new(fixture.tvl_records, id))
    }

    async fn rewards(
        &self,
        _chain_id: u64,
        _campaign_id: &str,
    ) -> Result<Snapshot<RewardSet>, MerklError> {
        let (fixture, id) = self.read()?;
        Ok(Snapshot::new(
            RewardSet {
                rows: fixture.rewards.rows,
                complete: fixture.rewards.complete,
            },
            id,
        ))
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct StateFixture {
    pub chain_id: u64,
    #[serde(default)]
    pub blocks: Vec<BlockAt>,
    #[serde(default)]
    pub accounts: Vec<AccountAt>,
    #[serde(default)]
    pub holdings: Vec<Holding>,
    /// Frozen `balanceOf` reads, for verify mode's reconstruction anchor.
    #[serde(default)]
    pub balances: Vec<BalanceAt>,
    /// Frozen `Transfer` logs.
    #[serde(default)]
    pub transfers: Vec<TransferAt>,
    /// The lending position the `positions` rows describe. When present it must
    /// equal the position a run selects, so a fixture recorded for Morpho
    /// collateral cannot silently answer a supply read.
    #[serde(default)]
    pub venue: Option<crate::positions::venue::VenuePosition>,
    /// Frozen point reads of that position, in its base units.
    #[serde(default)]
    pub positions: Vec<PositionAt>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct PositionAt {
    pub holder: String,
    pub block: u64,
    pub amount: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct BalanceAt {
    pub token: String,
    pub holder: String,
    pub block: u64,
    pub balance: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TransferAt {
    pub token: String,
    pub block: u64,
    pub log_index: u32,
    pub from: String,
    pub to: String,
    pub value: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct BlockAt {
    pub timestamp: i64,
    pub block: u64,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AccountAt {
    pub address: String,
    pub block: u64,
    pub gross: String,
    pub debt: String,
    /// Aave's health factor as a decimal string. Absent means the fixture does
    /// not pin one, which is distinct from pinning a safe value.
    #[serde(default)]
    pub health_factor: Option<String>,
    /// What the reading covers. Defaults to account-wide, which is what every
    /// fixture predating venue-scoped readings meant.
    #[serde(default)]
    pub scope: Option<AccountScope>,
    /// What `gross` and `debt` are quoted in. Defaults to USD, again matching
    /// the fixtures written before a reader could answer in anything else.
    #[serde(default)]
    pub denomination: Option<Denomination>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Holding {
    pub address: String,
    pub holds: bool,
}

/// Serves committed chain reads from a directory.
///
/// A fixture with no `state.json` yields no chain access at all, which is how a
/// Merkl-only campaign case is expressed.
#[derive(Debug)]
pub struct FixtureChainAccess {
    fixture: StateFixture,
}

impl FixtureChainAccess {
    /// Load `state.json` from `dir`, or `None` when the file is absent.
    ///
    /// # Errors
    /// Returns a message when the file exists but cannot be parsed — a broken
    /// fixture must fail loudly.
    pub fn load(dir: impl AsRef<Path>) -> Result<Option<Self>, String> {
        let path = dir.as_ref().join(STATE_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("fixture read {}: {error}", path.display()))?;
        let fixture: StateFixture = serde_json::from_slice(&bytes)
            .map_err(|error| format!("fixture parse {}: {error}", path.display()))?;
        Ok(Some(Self { fixture }))
    }
}

fn address_topic(text: &str) -> [u8; 32] {
    let mut word = [0u8; 32];
    if let Ok(address) = text.parse::<Address>() {
        word[12..].copy_from_slice(address.as_slice());
    }
    word
}

fn decimal(text: &str) -> Decimal {
    Decimal::from_str_exact(text).unwrap_or(Decimal::ZERO)
}

#[async_trait]
impl ChainAccess for FixtureChainAccess {
    fn chain_id(&self) -> u64 {
        self.fixture.chain_id
    }

    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError> {
        // The last committed block at or before the requested timestamp, which
        // is the same rule the live binary search applies.
        self.fixture
            .blocks
            .iter()
            .filter(|entry| entry.timestamp <= timestamp)
            .max_by_key(|entry| entry.timestamp)
            .map(|entry| entry.block)
            .ok_or(AdapterError::UnknownChain {
                protocol: "fixture",
                chain_id: self.fixture.chain_id,
            })
    }

    async fn leverage(
        &self,
        address: Address,
        _routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError> {
        let wanted = format!("{address:#x}");
        self.fixture
            .accounts
            .iter()
            .find(|entry| entry.address.eq_ignore_ascii_case(&wanted) && entry.block == block)
            .map(|entry| AccountState {
                address: wanted.clone(),
                chain_id: self.fixture.chain_id,
                block,
                scope: entry.scope.unwrap_or(AccountScope::WholeAccount),
                gross: decimal(&entry.gross),
                debt: decimal(&entry.debt),
                health_factor: entry.health_factor.as_deref().map(decimal),
                denomination: entry.denomination.clone().unwrap_or(Denomination::Usd),
            })
            .ok_or(AdapterError::UnknownChain {
                protocol: "fixture",
                chain_id: self.fixture.chain_id,
            })
    }

    async fn holds_incentivized_asset(
        &self,
        address: Address,
        _block: u64,
    ) -> Result<bool, AdapterError> {
        let wanted = format!("{address:#x}");
        Ok(self
            .fixture
            .holdings
            .iter()
            .find(|entry| entry.address.eq_ignore_ascii_case(&wanted))
            .is_some_and(|entry| entry.holds))
    }
}

#[async_trait]
impl crate::run::verify::ReconstructionAccess for FixtureChainAccess {
    fn chain_id(&self) -> u64 {
        self.fixture.chain_id
    }

    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError> {
        <Self as ChainAccess>::block_at_timestamp(self, timestamp).await
    }

    async fn block_timestamp(&self, block: u64) -> Result<i64, AdapterError> {
        self.fixture
            .blocks
            .iter()
            .find(|entry| entry.block == block)
            .map(|entry| entry.timestamp)
            .ok_or(AdapterError::UnknownChain {
                protocol: "fixture",
                chain_id: self.fixture.chain_id,
            })
    }

    async fn balance_of(
        &self,
        token: Address,
        holder: Address,
        block: u64,
    ) -> Result<alloy_primitives::U256, AdapterError> {
        let token_text = format!("{token:#x}");
        let holder_text = format!("{holder:#x}");
        self.fixture
            .balances
            .iter()
            .find(|entry| {
                entry.block == block
                    && entry.token.eq_ignore_ascii_case(&token_text)
                    && entry.holder.eq_ignore_ascii_case(&holder_text)
            })
            .and_then(|entry| alloy_primitives::U256::from_str_radix(&entry.balance, 10).ok())
            .ok_or(AdapterError::UnknownChain {
                protocol: "fixture",
                chain_id: self.fixture.chain_id,
            })
    }

    async fn transfer_logs(
        &self,
        token: Address,
        holder: Address,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<crate::adapters::rpc::LogEntry>, AdapterError> {
        use crate::positions::erc20::TRANSFER_TOPIC0;

        let token_text = format!("{token:#x}");
        let holder_topic = {
            let mut word = [0u8; 32];
            word[12..].copy_from_slice(holder.as_slice());
            word
        };

        Ok(self
            .fixture
            .transfers
            .iter()
            .filter(|entry| {
                entry.token.eq_ignore_ascii_case(&token_text)
                    && entry.block >= from_block
                    && entry.block <= to_block
            })
            .filter(|entry| {
                address_topic(&entry.from) == holder_topic
                    || address_topic(&entry.to) == holder_topic
            })
            .map(|entry| crate::adapters::rpc::LogEntry {
                block_number: entry.block,
                log_index: entry.log_index,
                topics: vec![
                    TRANSFER_TOPIC0,
                    address_topic(&entry.from),
                    address_topic(&entry.to),
                ],
                data: alloy_primitives::U256::from_str_radix(&entry.value, 10)
                    .unwrap_or_default()
                    .to_be_bytes::<32>()
                    .to_vec(),
            })
            .collect())
    }
    fn venue_reader(
        &self,
        position: &crate::positions::venue::VenuePosition,
    ) -> Result<Box<dyn crate::positions::venue::VenuePositionReader + '_>, AdapterError> {
        if let Some(recorded) = &self.fixture.venue {
            if recorded != position {
                return Err(AdapterError::UnknownChain {
                    protocol: "fixture records a different venue position than the run selected",
                    chain_id: self.fixture.chain_id,
                });
            }
        }
        Ok(Box::new(FixtureVenueReader {
            positions: &self.fixture.positions,
            chain_id: self.fixture.chain_id,
        }))
    }
}

/// Serves frozen position reads. A missing row is an error, never zero.
struct FixtureVenueReader<'a> {
    positions: &'a [PositionAt],
    chain_id: u64,
}

#[async_trait]
impl crate::positions::venue::VenuePositionReader for FixtureVenueReader<'_> {
    async fn position(
        &self,
        holder: Address,
        block: u64,
    ) -> Result<alloy_primitives::U256, AdapterError> {
        let wanted = format!("{holder:#x}");
        self.positions
            .iter()
            .find(|row| row.block == block && row.holder.eq_ignore_ascii_case(&wanted))
            .and_then(|row| alloy_primitives::U256::from_str_radix(&row.amount, 10).ok())
            .ok_or(AdapterError::UnknownChain {
                protocol: "fixture has no position read at this block",
                chain_id: self.chain_id,
            })
    }
}

/// Records every chain answer a run receives, so the run can be replayed
/// offline as a fixture.
///
/// Replay is exact by construction. A block is recorded with its **own**
/// timestamp, and the fixture answers `block_at_timestamp(t)` with the last
/// committed block at or before `t`. The live chain answered with the last
/// *real* block at or before `t`, and every committed block is a real block, so
/// no committed block can sit between the live answer and `t` — replay returns
/// the same block. The chain-tip probe replays as the latest committed block,
/// which is the tip the live run saw.
pub struct RecordingAccess<'a> {
    inner: &'a dyn crate::run::verify::ReconstructionAccess,
    log: std::sync::Mutex<Recorded>,
}

#[derive(Default)]
struct Recorded {
    blocks: std::collections::BTreeMap<u64, i64>,
    balances: Vec<BalanceAt>,
    transfers: Vec<TransferAt>,
    venue: Option<crate::positions::venue::VenuePosition>,
    positions: Vec<PositionAt>,
}

impl<'a> RecordingAccess<'a> {
    #[must_use]
    pub fn new(inner: &'a dyn crate::run::verify::ReconstructionAccess) -> Self {
        Self {
            inner,
            log: std::sync::Mutex::new(Recorded::default()),
        }
    }

    fn with_log(&self, f: impl FnOnce(&mut Recorded)) {
        if let Ok(mut log) = self.log.lock() {
            f(&mut log);
        }
    }

    /// Everything recorded, as a `state.json` document.
    #[must_use]
    pub fn state_json(&self) -> serde_json::Value {
        let Ok(log) = self.log.lock() else {
            return serde_json::Value::Null;
        };
        let mut positions = log.positions.clone();
        positions.sort_by(|a, b| (a.block, &a.holder).cmp(&(b.block, &b.holder)));
        positions.dedup_by(|a, b| a.block == b.block && a.holder == b.holder);
        serde_json::json!({
            "chain_id": self.inner.chain_id(),
            "blocks": log.blocks.iter().map(|(block, timestamp)| serde_json::json!({
                "timestamp": timestamp,
                "block": block,
            })).collect::<Vec<_>>(),
            "balances": log.balances.iter().map(|row| serde_json::json!({
                "token": row.token, "holder": row.holder, "block": row.block, "balance": row.balance,
            })).collect::<Vec<_>>(),
            "transfers": log.transfers.iter().map(|row| serde_json::json!({
                "token": row.token, "block": row.block, "log_index": row.log_index,
                "from": row.from, "to": row.to, "value": row.value,
            })).collect::<Vec<_>>(),
            "venue": log.venue,
            "positions": positions,
        })
    }
}

#[async_trait]
impl crate::run::verify::ReconstructionAccess for RecordingAccess<'_> {
    fn chain_id(&self) -> u64 {
        self.inner.chain_id()
    }

    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError> {
        let block = self.inner.block_at_timestamp(timestamp).await?;
        // The block's own timestamp, not the requested one: that is what makes
        // replay return this block for this request and no other.
        let own = self.inner.block_timestamp(block).await?;
        self.with_log(|log| {
            log.blocks.insert(block, own);
        });
        Ok(block)
    }

    async fn block_timestamp(&self, block: u64) -> Result<i64, AdapterError> {
        let timestamp = self.inner.block_timestamp(block).await?;
        self.with_log(|log| {
            log.blocks.insert(block, timestamp);
        });
        Ok(timestamp)
    }

    async fn balance_of(
        &self,
        token: Address,
        holder: Address,
        block: u64,
    ) -> Result<alloy_primitives::U256, AdapterError> {
        let balance = self.inner.balance_of(token, holder, block).await?;
        self.with_log(|log| {
            log.balances.push(BalanceAt {
                token: format!("{token:#x}"),
                holder: format!("{holder:#x}"),
                block,
                balance: balance.to_string(),
            });
        });
        Ok(balance)
    }

    async fn transfer_logs(
        &self,
        token: Address,
        holder: Address,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<crate::adapters::rpc::LogEntry>, AdapterError> {
        let logs = self
            .inner
            .transfer_logs(token, holder, from_block, to_block)
            .await?;
        self.with_log(|log| {
            for entry in &logs {
                let topic_address = |index: usize| {
                    entry
                        .topics
                        .get(index)
                        .map(|topic| format!("{:#x}", Address::from_slice(&topic[12..32])))
                        .unwrap_or_default()
                };
                log.transfers.push(TransferAt {
                    token: format!("{token:#x}"),
                    block: entry.block_number,
                    log_index: entry.log_index,
                    from: topic_address(1),
                    to: topic_address(2),
                    value: alloy_primitives::U256::from_be_slice(&entry.data).to_string(),
                });
            }
        });
        Ok(logs)
    }

    fn venue_reader(
        &self,
        position: &crate::positions::venue::VenuePosition,
    ) -> Result<Box<dyn crate::positions::venue::VenuePositionReader + '_>, AdapterError> {
        let inner = self.inner.venue_reader(position)?;
        self.with_log(|log| log.venue = Some(position.clone()));
        Ok(Box::new(RecordingVenueReader {
            inner,
            log: &self.log,
        }))
    }
}

struct RecordingVenueReader<'a> {
    inner: Box<dyn crate::positions::venue::VenuePositionReader + 'a>,
    log: &'a std::sync::Mutex<Recorded>,
}

#[async_trait]
impl crate::positions::venue::VenuePositionReader for RecordingVenueReader<'_> {
    async fn position(
        &self,
        holder: Address,
        block: u64,
    ) -> Result<alloy_primitives::U256, AdapterError> {
        let amount = self.inner.position(holder, block).await?;
        if let Ok(mut log) = self.log.lock() {
            log.positions.push(PositionAt {
                holder: format!("{holder:#x}"),
                block,
                amount: amount.to_string(),
            });
        }
        Ok(amount)
    }
}
