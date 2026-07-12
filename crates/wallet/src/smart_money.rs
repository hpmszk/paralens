//! Chain-wide smart-money ranking over [`WalletAnalysis`].
//!
//! This generalizes the protocol-scoped ranking in
//! `paralens-protocol::smart_money` to the whole chain: instead of grouping a
//! protocol's transactions by signer and ranking on a CSV-fed net-USD figure, it
//! ranks *analyzed wallets* on their **sellable** PnL (realized + liquidity-
//! haircut unrealized). Ranking on sellable value is the correctness gate — raw
//! unrealized paper value from thin or manipulated pools must never mint
//! phantom smart money.
//!
//! Excludes flagged actors, infrastructure, and block builders (the same shared
//! registry predicates the protocol ranking uses), so a coinbase or a bridge
//! relayer can never top the leaderboard.

use serde::{Deserialize, Serialize};

use paralens::registry::{is_block_builder, is_flagged, is_infrastructure_address};

use crate::wallet_engine::{WalletAnalysis, WalletKind};

/// One wallet's standing on the chain-wide smart-money leaderboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmartMoneyEntry {
    pub wallet: String,
    pub kind: WalletKind,
    pub confidence_pct: u8,
    pub tx_count: usize,
    pub realized_pnl_usd: Option<f64>,
    pub unrealized_sellable_usd: Option<f64>,
    /// `realized + sellable-unrealized`; the value the ranking sorts on.
    pub total_pnl_usd: Option<f64>,
    pub first_block: u64,
    pub last_block: u64,
    pub tags: Vec<String>,
}

/// Rank analyzed wallets into a smart-money leaderboard, most valuable first.
///
/// Sort key (descending): `total_pnl_usd` (sellable) → `realized_pnl_usd` →
/// `tx_count`. Unpriced wallets sort last (they cannot be shown to be smart
/// money) rather than being dropped, so the caller can still see activity.
#[must_use]
pub fn build_chain_smart_money(analyses: &[WalletAnalysis], limit: usize) -> Vec<SmartMoneyEntry> {
    let mut entries: Vec<SmartMoneyEntry> = analyses
        .iter()
        .filter(|a| {
            let w = a.wallet.trim();
            !w.is_empty()
                && !is_flagged(w)
                && !is_infrastructure_address(w)
                && !is_block_builder(w)
        })
        .map(entry_from_analysis)
        .collect();

    entries.sort_by(|a, b| {
        rank_key(b)
            .partial_cmp(&rank_key(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                realized_key(b)
                    .partial_cmp(&realized_key(a))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.tx_count.cmp(&a.tx_count))
    });
    entries.truncate(limit);
    entries
}

/// Sort scalar for total sellable PnL — unpriced wallets sink to the bottom.
fn rank_key(e: &SmartMoneyEntry) -> f64 {
    e.total_pnl_usd.unwrap_or(f64::NEG_INFINITY)
}

fn realized_key(e: &SmartMoneyEntry) -> f64 {
    e.realized_pnl_usd.unwrap_or(f64::NEG_INFINITY)
}

fn entry_from_analysis(a: &WalletAnalysis) -> SmartMoneyEntry {
    let mut tags: Vec<String> = Vec::new();
    if a.classification.smart_money_promoted {
        tags.push("smart-money".to_string());
    }
    // Top protocols the wallet touches, as affinity tags (up to 3).
    for p in a.intel.protocols.top_protocols.iter().take(3) {
        tags.push(p.label.clone());
    }

    SmartMoneyEntry {
        wallet: a.wallet.clone(),
        kind: a.classification.primary_kind,
        confidence_pct: a.classification.confidence_pct,
        tx_count: a.intel.observation.tx_count,
        realized_pnl_usd: a.economics.realized_usd,
        unrealized_sellable_usd: a.economics.unrealized_sellable_usd,
        total_pnl_usd: a.economics.total_pnl_usd,
        first_block: a.intel.observation.block_start,
        last_block: a.intel.observation.block_end,
        tags,
    }
}
