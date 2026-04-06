//! Helpers for benchmark regression: load CSV hashes and replay fixture, run engine, assert.

use std::collections::HashMap;
use std::path::Path;

use paralens::engine::RawTransaction;
use paralens::{run_with_semantic, FundingStrategy, SemanticClassification, SemanticStrategy};

use crate::replay_fixture::load_replay_txs;

/// Normalize tx hash to 0x-prefixed lowercase.
pub fn normalize_hash(h: &str) -> String {
    let h = h.trim().trim_start_matches("0x");
    if h.len() >= 64 {
        format!("0x{}", h.to_lowercase())
    } else {
        format!("0x{}", h)
    }
}

/// Approximate legacy `core_strategy` / narrative shape for benchmark manifests.
pub fn narrative_shape_label(semantic: &SemanticClassification) -> String {
    let en = &semantic.economic_narrative;
    if en.liquidation_shaped {
        "Liquidation".to_string()
    } else if !en.profit.is_empty() {
        "Arbitrage".to_string()
    } else if !en.route.is_empty() {
        "Swap".to_string()
    } else {
        match semantic.structural_profile.topology {
            paralens::TopologyKind::SingleExchange | paralens::TopologyKind::MultiExchange => {
                "Swap".to_string()
            }
            paralens::TopologyKind::PureTransfer | paralens::TopologyKind::MultiTransfer => {
                "TransferOnly".to_string()
            }
            paralens::TopologyKind::RoundTrip | paralens::TopologyKind::Complex => {
                "MultiHopTrade".to_string()
            }
        }
    }
}

/// Load benchmark CSV: returns vec of (tx_hash normalized,).
/// Skips header; requires tx_hash column. Returns empty if file missing or no rows.
pub fn load_benchmark_csv(path: &Path) -> Vec<String> {
    let mut rdr = match csv::Reader::from_path(path) {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let mut rows = Vec::new();
    for result in rdr.deserialize::<HashMap<String, String>>() {
        let record = match result {
            Ok(r) => r,
            Err(_) => continue,
        };
        let tx_hash = record
            .get("tx_hash")
            .map(|s| normalize_hash(s))
            .filter(|s| s.len() >= 66);
        if let Some(h) = tx_hash {
            rows.push(h);
        }
    }
    rows
}

/// Build map from normalized tx hash to RawTransaction from replay fixture.
pub fn replay_map(path_override: Option<&Path>) -> HashMap<String, RawTransaction> {
    let txs = load_replay_txs(path_override);
    txs.into_iter()
        .map(|raw| {
            let hash = format!("0x{}", hex::encode(raw.hash.0));
            (normalize_hash(&hash), raw)
        })
        .collect()
}

/// Run engine on one raw tx; return (semantic_strategy, narrative_shape, funding).
pub fn run_engine(raw: &RawTransaction) -> (Option<SemanticStrategy>, String, String) {
    let (_outcome, _gas, _movements, _transfers, _flow, _primitives, semantic, _) =
        run_with_semantic(raw.clone(), None);
    let shape = narrative_shape_label(&semantic);
    let funding = match &semantic.economic_narrative.strategy.funding_strategy {
        FundingStrategy::None => "None",
        FundingStrategy::FlashLoan { .. } => "FlashLoan",
        FundingStrategy::PreFunded => "PreFunded",
        FundingStrategy::Mixed => "Mixed",
    }
    .to_string();
    (semantic.semantic_strategy, shape, funding)
}

/// Expected semantics for a benchmark category (by file name).
#[derive(Clone, Debug)]
pub struct ExpectedSemantics {
    /// Allowed semantic strategies (any match passes).
    pub semantic_strategies: Vec<SemanticStrategy>,
    /// Allowed narrative shape labels (see [`narrative_shape_label`]).
    pub narrative_shapes: Vec<&'static str>,
    /// If true, funding must be FlashLoan.
    pub funding_flash_loan: bool,
}

impl ExpectedSemantics {
    pub fn flashloan() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::FlashLoanArbitrage,
                SemanticStrategy::FlashLoanLiquidation,
                SemanticStrategy::FlashLoanLeverage,
                SemanticStrategy::Arbitrage,
            ],
            narrative_shapes: vec!["Arbitrage"],
            funding_flash_loan: true,
        }
    }

    pub fn arbitrage() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::Arbitrage,
                SemanticStrategy::FlashLoanArbitrage,
            ],
            narrative_shapes: vec!["Arbitrage"],
            funding_flash_loan: false,
        }
    }

    pub fn simple_swap() -> Self {
        Self {
            semantic_strategies: vec![SemanticStrategy::SpotTrade],
            narrative_shapes: vec!["Swap"],
            funding_flash_loan: false,
        }
    }

    pub fn multihop_swap() -> Self {
        Self {
            semantic_strategies: vec![SemanticStrategy::SpotTrade], // or MultiHop if we add
            narrative_shapes: vec!["MultiHopTrade", "Swap"],
            funding_flash_loan: false,
        }
    }

    pub fn lp_add_remove() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::LiquidityProvision,
                SemanticStrategy::LiquidityRemoval,
            ],
            narrative_shapes: vec![], // LP narrative shape varies; rely on semantic
            funding_flash_loan: false,
        }
    }

    pub fn liquidation() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::Liquidation,
                SemanticStrategy::FlashLoanLiquidation,
            ],
            narrative_shapes: vec!["Liquidation"],
            funding_flash_loan: false,
        }
    }

    pub fn matches(&self, semantic: Option<SemanticStrategy>, shape: &str, funding: &str) -> bool {
        let sem_ok = self.semantic_strategies.is_empty()
            || semantic
                .map(|s| self.semantic_strategies.contains(&s))
                .unwrap_or(false);
        let shape_ok =
            self.narrative_shapes.is_empty() || self.narrative_shapes.contains(&shape);
        let fund_ok = !self.funding_flash_loan || funding == "FlashLoan";
        sem_ok && shape_ok && fund_ok
    }
}
