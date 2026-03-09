//! Helpers for benchmark regression: load CSV hashes and replay fixture, run engine, assert.

use std::collections::HashMap;
use std::path::Path;

use paralens::engine::RawTransaction;
use paralens::{run_with_semantic, CoreStrategy, FundingStrategy, SemanticStrategy};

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

/// Run engine on one raw tx; return (semantic_strategy, core_strategy, funding).
pub fn run_engine(raw: &RawTransaction) -> (Option<SemanticStrategy>, CoreStrategy, String) {
    let (_outcome, _gas, _movements, _transfers, _flow, _primitives, semantic) =
        run_with_semantic(raw.clone(), None);
    let core = semantic.economic_narrative.strategy.core_strategy;
    let funding = match &semantic.economic_narrative.strategy.funding_strategy {
        FundingStrategy::None => "None",
        FundingStrategy::FlashLoan { .. } => "FlashLoan",
        FundingStrategy::PreFunded => "PreFunded",
        FundingStrategy::Mixed => "Mixed",
    }
    .to_string();
    (semantic.semantic_strategy, core, funding)
}

/// Expected semantics for a benchmark category (by file name).
#[derive(Clone, Debug)]
pub struct ExpectedSemantics {
    /// Allowed semantic strategies (any match passes).
    pub semantic_strategies: Vec<SemanticStrategy>,
    /// Allowed core strategies (any match passes).
    pub core_strategies: Vec<CoreStrategy>,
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
            core_strategies: vec![CoreStrategy::Arbitrage],
            funding_flash_loan: true,
        }
    }

    pub fn arbitrage() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::Arbitrage,
                SemanticStrategy::FlashLoanArbitrage,
            ],
            core_strategies: vec![CoreStrategy::Arbitrage],
            funding_flash_loan: false,
        }
    }

    pub fn simple_swap() -> Self {
        Self {
            semantic_strategies: vec![SemanticStrategy::SpotTrade],
            core_strategies: vec![CoreStrategy::Swap],
            funding_flash_loan: false,
        }
    }

    pub fn multihop_swap() -> Self {
        Self {
            semantic_strategies: vec![SemanticStrategy::SpotTrade], // or MultiHop if we add
            core_strategies: vec![CoreStrategy::MultiHopTrade, CoreStrategy::Swap],
            funding_flash_loan: false,
        }
    }

    pub fn lp_add_remove() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::LiquidityProvision,
                SemanticStrategy::LiquidityRemoval,
            ],
            core_strategies: vec![], // narrative may not map LP to a CoreStrategy
            funding_flash_loan: false,
        }
    }

    pub fn liquidation() -> Self {
        Self {
            semantic_strategies: vec![
                SemanticStrategy::Liquidation,
                SemanticStrategy::FlashLoanLiquidation,
            ],
            core_strategies: vec![CoreStrategy::Liquidation],
            funding_flash_loan: false,
        }
    }

    pub fn matches(
        &self,
        semantic: Option<SemanticStrategy>,
        core: CoreStrategy,
        funding: &str,
    ) -> bool {
        let sem_ok = self.semantic_strategies.is_empty()
            || semantic
                .map(|s| self.semantic_strategies.contains(&s))
                .unwrap_or(false);
        let core_ok = self.core_strategies.is_empty() || self.core_strategies.contains(&core);
        let fund_ok = !self.funding_flash_loan || funding == "FlashLoan";
        sem_ok && core_ok && fund_ok
    }
}
