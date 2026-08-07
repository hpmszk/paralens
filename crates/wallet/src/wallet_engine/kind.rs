//! L9 — wallet meaning: the typed [`WalletKind`] taxonomy and the mapping from
//! the (string-labelled) archetype hypotheses of [`build_wallet_intel`] into a
//! durable, versioned [`WalletClassification`].
//!
//! The archetype scorers in `wallet_intel.rs` emit free-text labels for a human
//! reader. The engine needs a *typed* verdict that downstream storage, search,
//! and the smart-money ranking can pattern-match on without string-sniffing —
//! that is exactly what this layer adds. It also promotes a profitable trader to
//! [`WalletKind::SmartMoney`], which no single scorer can decide because it
//! requires the realized-PnL track record from L10 economics.

use serde::{Deserialize, Serialize};

use super::economics::WalletEconomics;
use crate::presentation::report::WalletIntelReport;

/// A durable, typed classification of what a wallet *is*. Grouped by
/// [`WalletCategory`], and deliberately kept to the variants the row schema can
/// actually justify — no archetype exists here without evidence behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WalletKind {
    // MEV / automated
    SearcherArbitrage,
    SearcherLiquidation,
    AggregatorRouterBot,
    // Trading
    SmartMoney,
    ActiveTrader,
    RetailTrader,
    // Infrastructure / operational
    Treasury,
    // Risk
    ExploitDrainer,
    // Fallback
    Unknown,
}

/// High-level grouping used by the leaderboard and search facets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WalletCategory {
    Mev,
    Trading,
    Infrastructure,
    Risk,
    Unknown,
}

impl WalletKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            WalletKind::SearcherArbitrage => "SearcherArbitrage",
            WalletKind::SearcherLiquidation => "SearcherLiquidation",
            WalletKind::AggregatorRouterBot => "AggregatorRouterBot",
            WalletKind::SmartMoney => "SmartMoney",
            WalletKind::ActiveTrader => "ActiveTrader",
            WalletKind::RetailTrader => "RetailTrader",
            WalletKind::Treasury => "Treasury",
            WalletKind::ExploitDrainer => "ExploitDrainer",
            WalletKind::Unknown => "Unknown",
        }
    }

    #[must_use]
    pub fn category(self) -> WalletCategory {
        match self {
            WalletKind::SearcherArbitrage
            | WalletKind::SearcherLiquidation
            | WalletKind::AggregatorRouterBot => WalletCategory::Mev,
            WalletKind::SmartMoney | WalletKind::ActiveTrader | WalletKind::RetailTrader => {
                WalletCategory::Trading
            }
            WalletKind::Treasury => WalletCategory::Infrastructure,
            WalletKind::ExploitDrainer => WalletCategory::Risk,
            WalletKind::Unknown => WalletCategory::Unknown,
        }
    }

    /// Map an archetype hypothesis label (as emitted by the `score_*` scorers)
    /// to its typed kind. Unknown labels degrade to [`WalletKind::Unknown`]
    /// rather than panicking, so a new scorer label never breaks the engine.
    #[must_use]
    fn from_archetype_label(label: &str) -> WalletKind {
        match label {
            l if l.starts_with("MEV Searcher") => WalletKind::SearcherArbitrage,
            l if l.starts_with("Aggregator-routed") => WalletKind::AggregatorRouterBot,
            l if l.starts_with("Retail") => WalletKind::RetailTrader,
            l if l.starts_with("Liquidation") => WalletKind::SearcherLiquidation,
            l if l.starts_with("Treasury") => WalletKind::Treasury,
            l if l.starts_with("Exploit") => WalletKind::ExploitDrainer,
            _ => WalletKind::Unknown,
        }
    }
}

/// The engine's typed verdict for a wallet, with the evidence trail preserved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletClassification {
    pub primary_kind: WalletKind,
    pub confidence_pct: u8,
    /// The human-readable archetype label the verdict came from.
    pub hypothesis: String,
    pub evidence: Vec<String>,
    pub contradictions: Vec<String>,
    /// Runner-up hypotheses `(kind, confidence)`, strongest first, so a consumer
    /// can see the classification was not clear-cut.
    pub alternates: Vec<(WalletKind, u8)>,
    /// True when the primary kind was promoted to [`WalletKind::SmartMoney`] by
    /// the PnL-track-record refinement rather than a base archetype scorer.
    pub smart_money_promoted: bool,
}

/// Minimum confidence for a base archetype to be taken as the primary kind;
/// below this the wallet is [`WalletKind::Unknown`] (insufficient signal).
const MIN_PRIMARY_CONFIDENCE: u8 = 40;

/// A wallet is promoted to [`WalletKind::SmartMoney`] only with a genuine, priced
/// realized-PnL track record over the window — never on paper/unrealized value.
const SMART_MONEY_MIN_REALIZED_USD: f64 = 10_000.0;
const SMART_MONEY_MIN_DISPOSALS: usize = 3;

/// Derive the typed [`WalletClassification`] from the intel report's ranked
/// archetype hypotheses plus the L10 economics track record.
#[must_use]
pub fn classify_wallet(
    intel: &WalletIntelReport,
    economics: &WalletEconomics,
) -> WalletClassification {
    // `archetype_hypotheses` is already sorted by confidence descending.
    let mut alternates: Vec<(WalletKind, u8)> = intel
        .archetype_hypotheses
        .iter()
        .skip(1)
        .map(|h| {
            (
                WalletKind::from_archetype_label(&h.archetype),
                h.confidence_pct,
            )
        })
        .collect();
    alternates.truncate(4);

    let top = intel.archetype_hypotheses.first();
    let (mut kind, confidence, hypothesis, evidence, contradictions) = match top {
        Some(h) if h.confidence_pct >= MIN_PRIMARY_CONFIDENCE => (
            WalletKind::from_archetype_label(&h.archetype),
            h.confidence_pct,
            h.archetype.clone(),
            h.supporting_evidence.clone(),
            h.contradicting_evidence.clone(),
        ),
        _ => (
            WalletKind::Unknown,
            top.map(|h| h.confidence_pct).unwrap_or(0),
            "insufficient signal".to_string(),
            Vec::new(),
            Vec::new(),
        ),
    };

    // SmartMoney refinement: a trader with a real, priced profit track record.
    // Exploit/searcher/infra kinds are never relabelled — SmartMoney is a
    // *trading* distinction, and profit alone must not launder a flagged actor.
    let mut smart_money_promoted = false;
    let realized = economics.realized_usd.unwrap_or(0.0);
    let is_traderish = matches!(
        kind,
        WalletKind::RetailTrader | WalletKind::ActiveTrader | WalletKind::Unknown
    );
    if is_traderish
        && realized >= SMART_MONEY_MIN_REALIZED_USD
        && economics.realized_disposals >= SMART_MONEY_MIN_DISPOSALS
    {
        kind = WalletKind::SmartMoney;
        smart_money_promoted = true;
    }

    WalletClassification {
        primary_kind: kind,
        confidence_pct: confidence,
        hypothesis,
        evidence,
        contradictions,
        alternates,
        smart_money_promoted,
    }
}
