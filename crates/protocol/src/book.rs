//! Buyer-scoped protocol report: "my book" instead of the whole firehose.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::report::ProtocolIntelReport;

#[derive(Debug, Clone, Serialize)]
pub struct BookReport {
    /// Vault addresses this book was scoped to.
    pub vaults: Vec<String>,
    /// Market ids touched by those vaults in the observed window.
    pub markets_in_book: Vec<String>,
    pub market_count: usize,
    pub markets: Vec<crate::markets::MarketRollup>,
    pub liquidations: Vec<crate::liquidations::LiquidationMarketStat>,
    pub findings: Vec<crate::findings::Finding>,
    pub deviations: Vec<crate::baseline::Deviation>,
    pub data_quality_caveats: Vec<String>,
}

#[must_use]
pub fn build_book_report(report: &ProtocolIntelReport, vaults: &[String]) -> BookReport {
    let requested: BTreeSet<String> = vaults.iter().map(|v| v.to_ascii_lowercase()).collect();
    let scoped_vaults: Vec<_> = report
        .vaults
        .iter()
        .filter(|v| requested.contains(&v.vault))
        .cloned()
        .collect();
    let mut market_ids: BTreeSet<String> = BTreeSet::new();
    for vault in &scoped_vaults {
        for change in &vault.allocation_changes {
            market_ids.insert(change.market_id.clone());
        }
    }

    let markets: Vec<_> = report
        .markets
        .iter()
        .filter(|m| market_ids.contains(&m.market_id))
        .cloned()
        .collect();
    let liquidations: Vec<_> = report
        .liquidations
        .by_market
        .iter()
        .filter(|m| market_ids.contains(&m.market_id))
        .cloned()
        .collect();
    let findings: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.subject.as_ref().is_some_and(|s| market_ids.contains(s)))
        .cloned()
        .collect();
    let deviations: Vec<_> = report
        .deviations
        .iter()
        .filter(|d| market_ids.contains(&d.subject))
        .cloned()
        .collect();
    let markets_in_book: Vec<String> = market_ids.into_iter().collect();

    BookReport {
        vaults: requested.into_iter().collect(),
        market_count: markets_in_book.len(),
        markets_in_book,
        markets,
        liquidations,
        findings,
        deviations,
        data_quality_caveats: report.data_quality.caveats.clone(),
    }
}
