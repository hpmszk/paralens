//! Enriched top-N users — cohort + wallet-layer intelligence + verification.
//!
//! Two honesty-preserving layers:
//! 1. **Feed enrichment** (offline, always available): cohort, activity stats,
//!    priced flow, and per-tx realized PnL summed *from the feed when present*.
//!    `archetype` stays `None` and `reconcile_status` stays `"unverified"`.
//! 2. **Deep upgrade** (pipeline-time, when wallet-layer artifacts exist): the
//!    scored archetype (`build_wallet_intel`), portfolio PnL
//!    (`compute_portfolio_pnl`), and the reconciliation verdict
//!    (`reconcile_wallet`) are *applied* onto the same record.
//!
//! A field that was not computed is absent — never defaulted to a number.

use std::collections::BTreeMap;

use paralens_wallet::presentation::report::{PortfolioPnl, WalletIntelReport};
use paralens_wallet::reconciliation::Drift;
use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::cohort::{classify_cohort, Cohort};
use crate::ProtocolDefinition;
use paralens::registry::{is_flagged, is_infrastructure_address};

#[derive(Debug, Clone, Serialize)]
pub struct EnrichedUser {
    pub wallet: String,
    pub cohort: Cohort,
    pub cohort_evidence: Vec<String>,
    pub tx_count: usize,
    pub first_block: u64,
    pub last_block: u64,
    /// Distinct markets touched (lowercase market ids).
    pub markets: Vec<String>,
    /// Σ|net_usd| over the user's priced txs — activity magnitude, not PnL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_usd: Option<f64>,
    /// Σ per-tx realized PnL from the feed, when the feed carried it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_pnl_usd: Option<f64>,
    /// Scored wallet archetype (deep upgrade only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype_confidence_pct: Option<u8>,
    /// Portfolio unrealized (sellable-marked) PnL text (deep upgrade only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrealized_usd: Option<String>,
    /// Multi-tx episode count from the behavioral profile (when computed) —
    /// the leaderboard's "has a full profile" signal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episodes: Option<usize>,
    /// "verified" | "drift" | "unverified" — never claimed without a check.
    pub reconcile_status: String,
    /// Number of assets that drifted at reconciliation (when it ran).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drifted_assets: Option<usize>,
    pub top_action: String,
}

/// The report's `users` section: cohort census, flow concentration, and the
/// enriched top-N leaderboard.
#[derive(Debug, Clone, Serialize)]
pub struct UsersSection {
    /// Distinct real users (flagged/infra/protocol contracts excluded).
    pub unique: usize,
    /// Cohort histogram over *all* users, not just the leaderboard.
    pub cohorts: BTreeMap<String, usize>,
    /// Share (0–100) of total priced flow held by the top 1 / 10 / 25 users.
    pub concentration_top1_pct: f64,
    pub concentration_top10_pct: f64,
    pub concentration_top25_pct: f64,
    pub top_wallets: Vec<EnrichedUser>,
}

/// Build the full `users` section.
#[must_use]
pub fn build_users(txs: &[ProtocolTx], def: &ProtocolDefinition, n: usize) -> UsersSection {
    let mut all = enrich_all(txs, def);
    let unique = all.len();
    let mut cohorts: BTreeMap<String, usize> = BTreeMap::new();
    for u in &all {
        *cohorts.entry(u.cohort.as_str().to_string()).or_default() += 1;
    }
    let mut flows: Vec<f64> = all.iter().filter_map(|u| u.flow_usd).collect();
    flows.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let total: f64 = flows.iter().sum();
    let share = |k: usize| -> f64 {
        if total <= 0.0 {
            0.0
        } else {
            100.0 * flows.iter().take(k).sum::<f64>() / total
        }
    };
    let (top1, top10, top25) = (share(1), share(10), share(25));
    all.truncate(n);
    UsersSection {
        unique,
        cohorts,
        concentration_top1_pct: top1,
        concentration_top10_pct: top10,
        concentration_top25_pct: top25,
        top_wallets: all,
    }
}

/// Feed-level enrichment for the top `n` users by priced flow (falling back to
/// activity), excluding flagged wallets, infrastructure, and the protocol's own
/// contracts.
#[must_use]
pub fn build_enriched_users(
    txs: &[ProtocolTx],
    def: &ProtocolDefinition,
    n: usize,
) -> Vec<EnrichedUser> {
    let mut users = enrich_all(txs, def);
    users.truncate(n);
    users
}

/// All users, enriched from the feed and ranked by flow then activity.
fn enrich_all(txs: &[ProtocolTx], def: &ProtocolDefinition) -> Vec<EnrichedUser> {
    let mut by_signer: BTreeMap<&str, Vec<&ProtocolTx>> = BTreeMap::new();
    for tx in txs {
        let w = tx.signer.as_str();
        if w.is_empty() || is_flagged(w) || is_infrastructure_address(w) || def.contains(w) {
            continue;
        }
        by_signer.entry(w).or_default().push(tx);
    }

    let mut users: Vec<EnrichedUser> = by_signer
        .into_iter()
        .map(|(wallet, rows)| {
            let call = classify_cohort(&rows);
            let mut flow: Option<f64> = None;
            let mut pnl: Option<f64> = None;
            let mut actions: BTreeMap<&str, usize> = BTreeMap::new();
            let mut markets: BTreeMap<&str, ()> = BTreeMap::new();
            let (mut first, mut last) = (u64::MAX, 0u64);
            for tx in &rows {
                if let Some(v) = tx.net_usd {
                    *flow.get_or_insert(0.0) += v.abs();
                }
                if let Some(v) = tx.realized_pnl_usd {
                    *pnl.get_or_insert(0.0) += v;
                }
                first = first.min(tx.block);
                last = last.max(tx.block);
                for a in &tx.morpho_actions {
                    *actions.entry(a.action.as_str()).or_default() += 1;
                    markets.insert(a.market_id.as_str(), ());
                }
            }
            let top_action = actions
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map(|(k, _)| (*k).to_string())
                .unwrap_or_default();
            EnrichedUser {
                wallet: wallet.to_string(),
                cohort: call.cohort,
                cohort_evidence: call.evidence,
                tx_count: rows.len(),
                first_block: if first == u64::MAX { 0 } else { first },
                last_block: last,
                markets: markets.keys().map(|m| (*m).to_string()).collect(),
                flow_usd: flow,
                realized_pnl_usd: pnl,
                archetype: None,
                archetype_confidence_pct: None,
                unrealized_usd: None,
                episodes: None,
                reconcile_status: "unverified".to_string(),
                drifted_assets: None,
                top_action,
            }
        })
        .collect();

    // Rank by priced flow, then activity — magnitude of protocol involvement.
    users.sort_by(|a, b| {
        let key = |u: &EnrichedUser| (u.flow_usd.unwrap_or(0.0), u.tx_count as f64);
        key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    users
}

impl EnrichedUser {
    /// Deep upgrade: attach the wallet layer's top archetype hypothesis and
    /// portfolio PnL. `pnl` values are the wallet report's display figures.
    pub fn apply_wallet_intel(&mut self, intel: &WalletIntelReport, pnl: Option<&PortfolioPnl>) {
        if let Some(top) = intel.archetype_hypotheses.first() {
            self.archetype = Some(top.archetype.clone());
            self.archetype_confidence_pct = Some(top.confidence_pct);
        }
        if let Some(p) = pnl {
            if p.unrealized_usd.available {
                self.unrealized_usd = Some(p.unrealized_usd.text.clone());
            }
        }
    }

    /// Attach the trimmed behavioral-profile summary (the full profile ships
    /// as its own per-wallet artifact; the leaderboard carries the headline).
    pub fn apply_profile(&mut self, profile: &crate::profile::WalletProfile) {
        if let Some(a) = &profile.archetype {
            self.archetype = Some(a.archetype.clone());
            self.archetype_confidence_pct = Some(a.confidence_pct);
        }
        self.episodes = Some(profile.episodes);
    }

    /// Deep upgrade: record the reconciliation verdict. Empty drift list =
    /// balances provably match chain state.
    pub fn apply_reconcile(&mut self, drifts: &[Drift]) {
        self.drifted_assets = Some(drifts.len());
        self.reconcile_status = if drifts.is_empty() {
            "verified".to_string()
        } else {
            "drift".to_string()
        };
    }
}
