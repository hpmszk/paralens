//! The Merkl API surface this crate consumes.
//!
//! Every fetch returns a [`Snapshot`]: the typed value plus the content id of
//! the exact bytes it was parsed from. Downstream code pins those ids into the
//! run record, which is what makes a past run reproducible after Merkl's live
//! numbers have moved on.

use async_trait::async_trait;
use serde_json::value::RawValue;

use crate::determinism::{content_id_bytes, ContentId};
use crate::merkl::archive::{Archive, ArchiveError};
use crate::merkl::model::{CampaignRow, OpportunityRow, RewardRow, TvlRecord};
use crate::merkl::rate_limit::RateLimiter;

/// Public Merkl API root.
pub const DEFAULT_BASE_URL: &str = "https://api.merkl.xyz";

/// Page size. The API accepts up to 100.
const PAGE_ITEMS: usize = 100;

/// Hard stop on reward pagination. Reaching it means the recipient list was
/// larger than we were willing to walk, and the set is marked incomplete rather
/// than quietly truncated.
const MAX_REWARD_PAGES: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum MerklError {
    #[error("merkl request to {url} failed: {source}")]
    Transport {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("merkl {url} returned HTTP {status}{}", body_suffix(.body))]
    Status {
        url: String,
        status: u16,
        body: String,
    },
    #[error("merkl {url} returned a body this crate cannot parse: {detail}")]
    Decode { url: String, detail: String },
    #[error("merkl returned no campaign for id {0}")]
    CampaignNotFound(String),
    #[error(
        "merkl returned campaign {returned} when {requested} was requested — \
         refusing to analyze the wrong campaign"
    )]
    CampaignIdentityMismatch { requested: String, returned: String },
    #[error(transparent)]
    Archive(#[from] ArchiveError),
}

fn body_suffix(body: &str) -> String {
    if body.trim().is_empty() {
        String::new()
    } else {
        format!(": {}", body.chars().take(200).collect::<String>())
    }
}

/// A typed value plus the content id of the bytes it came from.
#[derive(Debug, Clone)]
pub struct Snapshot<T> {
    pub value: T,
    pub id: ContentId,
}

impl<T> Snapshot<T> {
    #[must_use]
    pub fn new(value: T, id: ContentId) -> Self {
        Self { value, id }
    }

    /// Transform the value, keeping the provenance id.
    #[must_use]
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Snapshot<U> {
        Snapshot {
            value: f(self.value),
            id: self.id,
        }
    }
}

/// Every recipient Merkl reports for a campaign.
#[derive(Debug, Clone)]
pub struct RewardSet {
    pub rows: Vec<RewardRow>,
    /// Whether pagination terminated naturally.
    ///
    /// `false` means the list was cut short, and shares normalized over what we
    /// observed would be inflated. A hard gate, never a warning — see
    /// [`crate::refusal::RefusalReason::RewardSetIncomplete`].
    ///
    /// Note that `true` is necessary but not sufficient: a server-side cap can
    /// terminate a walk that looks natural. The budget cross-check (invariant
    /// I7) is the backstop.
    pub complete: bool,
}

/// The live merkle root for a chain, and when its dispute period closes.
///
/// `end_of_dispute_period` is the instant a recipient's `amount` accrued to.
/// Identified empirically rather than assumed: on a live campaign, the window
/// length implied by an exited holder's share ratio landed within **40 seconds**
/// of this timestamp over a 612,040-second span.
///
/// This matters because a reconstruction has to integrate over the *same*
/// interval the claim accrued over. Clamping to anything else — the last TVL
/// observation, say — leaves a recipient whose balance moved with a share that
/// is not comparable to the claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootInfo {
    pub root: String,
    pub end_of_dispute_period: i64,
}

#[async_trait]
pub trait MerklClient: Send + Sync {
    /// The live root for `chain_id`, which pins the accrual cutoff.
    async fn live_root(&self, chain_id: u64) -> Result<Snapshot<RootInfo>, MerklError>;

    async fn campaign_by_id(&self, campaign_id: &str) -> Result<Snapshot<CampaignRow>, MerklError>;

    /// Every campaign on an opportunity — used to detect concurrent campaigns
    /// sharing one pool's TVL.
    async fn campaigns_for_opportunity(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<Vec<CampaignRow>>, MerklError>;

    async fn opportunity(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<OpportunityRow>, MerklError>;

    async fn tvl_records(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<Vec<TvlRecord>>, MerklError>;

    async fn rewards(
        &self,
        chain_id: u64,
        campaign_id: &str,
    ) -> Result<Snapshot<RewardSet>, MerklError>;
}

/// Live HTTP client. Rate-limited, and archives every body it parses.
#[derive(Debug)]
pub struct HttpMerklClient {
    http: reqwest::Client,
    base_url: String,
    limiter: RateLimiter,
    archive: Option<Archive>,
    api_key: Option<String>,
}

impl HttpMerklClient {
    #[must_use]
    pub fn new(archive: Option<Archive>) -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url: DEFAULT_BASE_URL.to_string(),
            limiter: RateLimiter::anonymous(),
            archive,
            api_key: std::env::var("MERKL_API_KEY")
                .ok()
                .filter(|key| !key.trim().is_empty()),
        }
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// GET `path`, archive the body, and return it with its content id.
    async fn get_bytes(&self, path: &str) -> Result<(Vec<u8>, ContentId), MerklError> {
        let url = format!("{}{path}", self.base_url);
        self.limiter.acquire().await;

        let mut request = self.http.get(&url).header("accept", "application/json");
        if let Some(key) = &self.api_key {
            request = request.header("x-api-key", key);
        }
        let response = request
            .send()
            .await
            .map_err(|source| MerklError::Transport {
                url: url.clone(),
                source,
            })?;

        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|source| MerklError::Transport {
                url: url.clone(),
                source,
            })?
            .to_vec();

        if !status.is_success() {
            return Err(MerklError::Status {
                url,
                status: status.as_u16(),
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }

        let id = match &self.archive {
            Some(archive) => archive.put(&bytes).await?,
            None => content_id_bytes(&bytes),
        };
        Ok((bytes, id))
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<Snapshot<T>, MerklError> {
        let (bytes, id) = self.get_bytes(path).await?;
        let value = serde_json::from_slice(&bytes).map_err(|error| MerklError::Decode {
            url: format!("{}{path}", self.base_url),
            detail: error.to_string(),
        })?;
        Ok(Snapshot::new(value, id))
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootRow {
    live: Option<String>,
    tree: Option<String>,
    end_of_dispute_period: Option<serde_json::Value>,
}

#[async_trait]
impl MerklClient for HttpMerklClient {
    async fn live_root(&self, chain_id: u64) -> Result<Snapshot<RootInfo>, MerklError> {
        let path = format!("/v4/roots/live?chainId={chain_id}");
        let snapshot: Snapshot<std::collections::BTreeMap<String, RootRow>> =
            self.get_json(&path).await?;
        let Snapshot { value: bychain, id } = snapshot;
        let row = bychain
            .get(&chain_id.to_string())
            .ok_or_else(|| MerklError::Decode {
                url: format!("{}{path}", self.base_url),
                detail: format!("no root reported for chain {chain_id}"),
            })?;
        // The field arrives as a quoted number on some chains and a bare one on
        // others, so take it through its text either way.
        let end_of_dispute_period = row
            .end_of_dispute_period
            .as_ref()
            .and_then(|value| match value {
                serde_json::Value::String(text) => text.trim().parse::<i64>().ok(),
                serde_json::Value::Number(number) => number.as_i64(),
                _ => None,
            })
            .ok_or_else(|| MerklError::Decode {
                url: format!("{}{path}", self.base_url),
                detail: "root has no usable endOfDisputePeriod".to_string(),
            })?;
        Ok(Snapshot::new(
            RootInfo {
                root: row
                    .live
                    .clone()
                    .or_else(|| row.tree.clone())
                    .unwrap_or_default(),
                end_of_dispute_period,
            },
            id,
        ))
    }

    async fn campaign_by_id(&self, campaign_id: &str) -> Result<Snapshot<CampaignRow>, MerklError> {
        let path = format!("/v4/campaigns?campaignId={campaign_id}&items=5");
        let snapshot: Snapshot<Vec<CampaignRow>> = self.get_json(&path).await?;
        let Snapshot { value: rows, id } = snapshot;
        let row = rows
            .into_iter()
            .find(|row| row.campaign_id.eq_ignore_ascii_case(campaign_id))
            .ok_or_else(|| MerklError::CampaignNotFound(campaign_id.to_string()))?;
        // Identity validation, the same guard `FixtureProvider` applies: a
        // mislabeled response must fail loudly rather than silently analyze the
        // wrong campaign.
        if !row.campaign_id.eq_ignore_ascii_case(campaign_id) {
            return Err(MerklError::CampaignIdentityMismatch {
                requested: campaign_id.to_string(),
                returned: row.campaign_id,
            });
        }
        Ok(Snapshot::new(row, id))
    }

    async fn campaigns_for_opportunity(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<Vec<CampaignRow>>, MerklError> {
        // `items=100`, never `items=1`: fetching a single row would structurally
        // hide concurrent campaigns sharing this opportunity's TVL.
        let path = format!("/v4/campaigns?opportunityId={opportunity_id}&items={PAGE_ITEMS}");
        self.get_json(&path).await
    }

    async fn opportunity(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<OpportunityRow>, MerklError> {
        self.get_json(&format!("/v4/opportunities/{opportunity_id}"))
            .await
    }

    async fn tvl_records(
        &self,
        opportunity_id: &str,
    ) -> Result<Snapshot<Vec<TvlRecord>>, MerklError> {
        self.get_json(&format!("/v4/opportunities/{opportunity_id}/tvl-records"))
            .await
    }

    async fn rewards(
        &self,
        chain_id: u64,
        campaign_id: &str,
    ) -> Result<Snapshot<RewardSet>, MerklError> {
        let mut rows = Vec::new();
        let mut pages: Vec<Box<RawValue>> = Vec::new();
        let mut complete = false;

        for page in 0..MAX_REWARD_PAGES {
            let path = format!(
                "/v4/rewards?chainId={chain_id}&campaignId={campaign_id}&items={PAGE_ITEMS}&page={page}"
            );
            let (bytes, _) = self.get_bytes(&path).await?;
            let batch: Vec<RewardRow> =
                serde_json::from_slice(&bytes).map_err(|error| MerklError::Decode {
                    url: format!("{}{path}", self.base_url),
                    detail: error.to_string(),
                })?;
            let raw: Box<RawValue> =
                serde_json::from_slice(&bytes).map_err(|error| MerklError::Decode {
                    url: format!("{}{path}", self.base_url),
                    detail: error.to_string(),
                })?;
            pages.push(raw);

            let short_page = batch.len() < PAGE_ITEMS;
            rows.extend(batch);
            if short_page {
                complete = true;
                break;
            }
        }

        // Archive the raw pages together, so a replay resolves the whole set
        // from one id and sees exactly the bodies this run parsed.
        let archived = serde_json::json!({ "complete": complete, "pages": pages });
        let bytes = serde_json::to_vec(&archived).map_err(|error| MerklError::Decode {
            url: format!("{}/v4/rewards", self.base_url),
            detail: error.to_string(),
        })?;
        let id = match &self.archive {
            Some(archive) => archive.put(&bytes).await?,
            None => content_id_bytes(&bytes),
        };

        Ok(Snapshot::new(RewardSet { rows, complete }, id))
    }
}
