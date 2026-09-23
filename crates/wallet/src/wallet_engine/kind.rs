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
use super::positions::PositionFeatures;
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
    // Capital / lending
    LeveredLender,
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
    Capital,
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
            WalletKind::LeveredLender => "LeveredLender",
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
            WalletKind::LeveredLender => WalletCategory::Capital,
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

/// A wallet is classified [`WalletKind::LeveredLender`] only on *structural*
/// leverage: it holds a debt balance beside a supply balance on the same venue.
/// Borrowing on one market while supplying on another is two unlevered
/// positions, and the venue-scoped count already refuses to conflate them.
const LEVERED_MIN_VENUE_PCT: f64 = 0.5;

/// Derive the typed [`WalletClassification`] from the intel report's ranked
/// archetype hypotheses plus the L10 economics track record.
#[must_use]
pub fn classify_wallet(
    intel: &WalletIntelReport,
    economics: &WalletEconomics,
    positions: &PositionFeatures,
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

    // Levered-lender refinement. Placed after SmartMoney deliberately: profit
    // and leverage are orthogonal, and a levered position says what the capital
    // *is*, which the execution-shaped scorers in `wallet_intel` cannot see at
    // all — their entire feature basis is MEV and trading.
    //
    // Only `Unknown` and the two retail/active trader kinds are relabelled. A
    // searcher, an exploiter or a treasury that also happens to borrow keeps
    // its kind: leverage is a weaker claim than any of those and must not
    // overwrite them.
    let mut evidence = evidence;
    let mut contradictions = contradictions;
    let (mut kind, mut confidence, mut hypothesis) = (kind, confidence, hypothesis);
    let relabelable = matches!(
        kind,
        WalletKind::Unknown | WalletKind::RetailTrader | WalletKind::ActiveTrader
    );
    if relabelable && positions.levered_venue_pct >= LEVERED_MIN_VENUE_PCT {
        kind = WalletKind::LeveredLender;
        hypothesis = "Levered lender / borrow-against-collateral".to_string();
        confidence = levered_confidence(positions);
        evidence = levered_evidence(positions);
        contradictions = levered_contradictions(positions);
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

/// Additive, capped confidence — the same shape the `score_*` archetypes use.
///
/// Holding debt beside supply is the load-bearing fact and carries most of the
/// weight; looping and persistence refine it.
fn levered_confidence(p: &PositionFeatures) -> u8 {
    let mut score = 55u8;
    if p.levered_venue_pct >= 0.99 {
        score += 15;
    }
    if p.supply_after_borrow_cycles >= 1 {
        score += 10;
    }
    if p.supply_after_borrow_cycles >= 3 {
        score += 5;
    }
    if p.position_persistence >= 0.5 {
        score += 5;
    }
    score.min(90)
}

fn levered_evidence(p: &PositionFeatures) -> Vec<String> {
    let mut out = vec![format!(
        "holds debt beside supply on {} of {} venue(s) ({:.0}%)",
        p.levered_venues,
        p.venues,
        p.levered_venue_pct * 100.0
    )];
    if p.supply_after_borrow_cycles > 0 {
        out.push(format!(
            "{} supply increase(s) followed a borrow on the same venue (alternation, not proof of funding)",
            p.supply_after_borrow_cycles
        ));
    }
    if p.position_persistence >= 0.5 {
        out.push(format!(
            "a position was open for {:.0}% of the window",
            p.position_persistence * 100.0
        ));
    }
    out
}

/// Contradicting evidence, tracked so the confidence can be *defended* — the
/// same discipline the existing six archetypes follow.
fn levered_contradictions(p: &PositionFeatures) -> Vec<String> {
    let mut out = Vec::new();
    if p.supply_after_borrow_cycles == 0 {
        out.push("no supply increase followed a borrow: levered, but no looping observed".into());
    }
    if p.fully_exited_pct >= 0.5 {
        out.push(format!(
            "{:.0}% of positions were fully unwound inside the window",
            p.fully_exited_pct * 100.0
        ));
    }
    if p.retained_exposure_ratio <= 0.25 {
        out.push(format!(
            "only {:.0}% of peak exposure survived to the end of the window",
            p.retained_exposure_ratio * 100.0
        ));
    }
    if p.position_persistence < 0.25 {
        out.push(format!(
            "positions were open for only {:.0}% of the window",
            p.position_persistence * 100.0
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::report::{build_wallet_intel, ArchetypeHypothesis, ReportMeta};

    fn intel_with(archetype: &str, confidence: u8) -> WalletIntelReport {
        // Built through the real constructor, then the one axis under test is
        // overridden — so the rest of the report stays whatever the engine
        // actually produces for an empty window.
        let meta = ReportMeta {
            wallet: "0x0000000000000000000000000000000000000001".into(),
            chain: "ethereum".into(),
            generated: "2026-09-23".into(),
        };
        let mut report = build_wallet_intel(&meta, &[], None);
        report.archetype_hypotheses = vec![ArchetypeHypothesis {
            archetype: archetype.to_string(),
            confidence_pct: confidence,
            supporting_evidence: vec!["seed".into()],
            contradicting_evidence: Vec::new(),
        }];
        report
    }

    fn levered(pct: f64, cycles: usize) -> PositionFeatures {
        PositionFeatures {
            venues: 2,
            levered_venues: (2.0 * pct).round() as usize,
            levered_venue_pct: pct,
            supply_after_borrow_cycles: cycles,
            position_persistence: 0.8,
            fully_exited_pct: 0.0,
            retained_exposure_ratio: 1.0,
        }
    }

    #[test]
    fn an_unclassified_wallet_holding_debt_beside_supply_becomes_a_levered_lender() {
        // The gap this closes: every existing scorer is execution-shaped, so a
        // wallet that supplies and borrows and does nothing else scores nothing
        // anywhere and lands in `Unknown`.
        let c = classify_wallet(
            &intel_with("Retail / discretionary trader", 10),
            &WalletEconomics::empty(),
            &levered(1.0, 2),
        );
        assert_eq!(c.primary_kind, WalletKind::LeveredLender);
        assert_eq!(c.primary_kind.category(), WalletCategory::Capital);
        assert!(c.confidence_pct >= 55 && c.confidence_pct <= 90, "{c:?}");
    }

    #[test]
    fn borrowing_on_one_venue_while_supplying_another_is_not_leverage() {
        // levered_venue_pct below the threshold: two unlevered positions.
        let c = classify_wallet(
            &intel_with("Retail / discretionary trader", 55),
            &WalletEconomics::empty(),
            &levered(0.0, 0),
        );
        assert_eq!(c.primary_kind, WalletKind::RetailTrader);
    }

    #[test]
    fn leverage_never_overwrites_a_flagged_exploiter() {
        // Profit laundering has an analogue here: an exploiter that also
        // borrows must not be relabelled into a benign capital archetype.
        let c = classify_wallet(
            &intel_with("Exploit / Funds Movement", 95),
            &WalletEconomics::empty(),
            &levered(1.0, 5),
        );
        assert_eq!(c.primary_kind, WalletKind::ExploitDrainer);
    }

    #[test]
    fn leverage_never_overwrites_a_searcher() {
        let c = classify_wallet(
            &intel_with("MEV Searcher / automated arbitrage", 88),
            &WalletEconomics::empty(),
            &levered(1.0, 4),
        );
        assert_eq!(c.primary_kind, WalletKind::SearcherArbitrage);
    }

    #[test]
    fn a_wallet_with_no_positions_is_unaffected() {
        let c = classify_wallet(
            &intel_with("Retail / discretionary trader", 60),
            &WalletEconomics::empty(),
            &PositionFeatures::default(),
        );
        assert_eq!(c.primary_kind, WalletKind::RetailTrader);
    }

    #[test]
    fn confidence_rises_with_looping_and_is_capped() {
        let none = levered_confidence(&levered(1.0, 0));
        let looped = levered_confidence(&levered(1.0, 5));
        assert!(looped > none, "{looped} !> {none}");
        assert!(looped <= 90, "confidence must stay capped: {looped}");
    }

    #[test]
    fn an_unwound_position_is_recorded_as_contradicting_evidence() {
        // The discipline the existing six archetypes follow: a confidence
        // number has to be defensible, so what argues against it is carried.
        let features = PositionFeatures {
            venues: 1,
            levered_venues: 1,
            levered_venue_pct: 1.0,
            supply_after_borrow_cycles: 0,
            position_persistence: 0.1,
            fully_exited_pct: 1.0,
            retained_exposure_ratio: 0.0,
        };
        let c = classify_wallet(
            &intel_with("Retail / discretionary trader", 20),
            &WalletEconomics::empty(),
            &features,
        );
        assert_eq!(c.primary_kind, WalletKind::LeveredLender);
        assert!(
            c.contradictions.len() >= 3,
            "expected exit/retention/persistence contradictions, got {:?}",
            c.contradictions
        );
        assert!(c.contradictions.iter().any(|e| e.contains("unwound")));
    }

    #[test]
    fn the_label_round_trips_through_the_typed_kind() {
        assert_eq!(WalletKind::LeveredLender.as_str(), "LeveredLender");
    }
}
