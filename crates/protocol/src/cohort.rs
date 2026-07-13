//! Protocol-native user cohorts — what a wallet *is* inside this protocol.
//!
//! Distinct from the generic wallet archetypes (MEV searcher, retail, …): a
//! cohort is defined purely by protocol-grain behavior (action mix, market
//! fan-out, batch routing, revert pattern). Rules are deterministic and
//! **conservative**: when evidence is thin the call is `OneShot` or `Regular`,
//! never a confident wrong label. Every call carries its evidence.

use std::collections::{BTreeMap, BTreeSet};

use paralens::morpho::MorphoAction;
use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::liquidations::LIQUIDATE_SELECTOR;

/// Supply-side USD flow at which a supplier counts as a whale.
const WHALE_SUPPLY_USD: f64 = 1_000_000.0;
/// Borrow actions (across ≥2 days) at which borrowing is "serial".
const SERIAL_BORROWS: usize = 3;
/// Reverted-tx count + share marking a wallet revert-prone.
const REVERT_PRONE_COUNT: usize = 3;
const REVERT_PRONE_SHARE: f64 = 0.30;
/// Distinct markets + tx floor for the allocator (reallocation) pattern.
const ALLOCATOR_MARKETS: usize = 4;
const ALLOCATOR_TXS: usize = 10;
/// Distinct `onBehalf` owners served for the integrator pattern.
const INTEGRATOR_OWNERS: usize = 3;

/// The protocol-native cohorts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cohort {
    LiquidatorBot,
    RevertProne,
    CuratorAllocator,
    BatchIntegrator,
    WhaleSupplier,
    SerialBorrower,
    OneShot,
    /// No strong signal — an honest fallback, never dressed up.
    Regular,
}

impl Cohort {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Cohort::LiquidatorBot => "liquidator_bot",
            Cohort::RevertProne => "revert_prone",
            Cohort::CuratorAllocator => "curator_allocator",
            Cohort::BatchIntegrator => "batch_integrator",
            Cohort::WhaleSupplier => "whale_supplier",
            Cohort::SerialBorrower => "serial_borrower",
            Cohort::OneShot => "one_shot",
            Cohort::Regular => "regular",
        }
    }
}

/// A cohort call with the facts that produced it.
#[derive(Debug, Clone, Serialize)]
pub struct CohortCall {
    pub cohort: Cohort,
    pub evidence: Vec<String>,
}

/// Per-signer facts the rules read. Public so tests and enrichment can inspect.
#[derive(Debug, Clone, Default)]
pub struct SignerProfile {
    pub tx_count: usize,
    pub reverted: usize,
    pub batch_txs: usize,
    pub actions: BTreeMap<MorphoAction, usize>,
    pub markets: BTreeSet<String>,
    pub on_behalf_owners: BTreeSet<String>,
    pub borrow_days: BTreeSet<String>,
    pub failed_liq_attempts: usize,
    /// Σ|net_usd| over the signer's supply-side single-action txs.
    pub supply_flow_usd: f64,
}

/// Build the profile from one signer's protocol-scoped txs.
#[must_use]
pub fn profile(txs: &[&ProtocolTx]) -> SignerProfile {
    let mut p = SignerProfile::default();
    for tx in txs {
        p.tx_count += 1;
        if tx.reverted {
            p.reverted += 1;
            if tx.tx_selector == LIQUIDATE_SELECTOR {
                p.failed_liq_attempts += 1;
            }
            continue;
        }
        if tx.intent.starts_with("Batch") || tx.morpho_actions.len() > 1 {
            p.batch_txs += 1;
        }
        let single_supply_usd = (tx.morpho_actions.len() == 1
            && matches!(
                tx.morpho_actions[0].action,
                MorphoAction::Supply | MorphoAction::SupplyCollateral
            ))
        .then(|| tx.net_usd.map(f64::abs))
        .flatten();
        if let Some(v) = single_supply_usd {
            p.supply_flow_usd += v;
        }
        for a in &tx.morpho_actions {
            *p.actions.entry(a.action).or_default() += 1;
            p.markets.insert(a.market_id.clone());
            if let Some(ob) = &a.on_behalf {
                p.on_behalf_owners.insert(ob.clone());
            }
            if a.action == MorphoAction::Borrow && !tx.date.is_empty() {
                p.borrow_days.insert(tx.date.clone());
            }
        }
    }
    p
}

/// Classify one signer. Rules are ordered most-specific-first; the first rule
/// whose evidence holds wins.
#[must_use]
pub fn classify_cohort(txs: &[&ProtocolTx]) -> CohortCall {
    let p = profile(txs);
    let total_actions: usize = p.actions.values().sum();
    let liqs = p.actions.get(&MorphoAction::Liquidate).copied().unwrap_or(0);
    let borrows = p.actions.get(&MorphoAction::Borrow).copied().unwrap_or(0);

    // Liquidator bot: liquidations are the wallet's business, not a side effect.
    if liqs >= 2 || (liqs >= 1 && total_actions > 0 && liqs * 2 >= total_actions) || p.failed_liq_attempts >= 2 {
        return CohortCall {
            cohort: Cohort::LiquidatorBot,
            evidence: vec![
                format!("{liqs} liquidation(s) of {total_actions} action(s)"),
                format!("{} failed attempt(s)", p.failed_liq_attempts),
                format!("{} market(s)", p.markets.len()),
            ],
        };
    }
    // Revert-prone: a live operational-risk signal.
    if p.reverted >= REVERT_PRONE_COUNT
        && p.tx_count > 0
        && p.reverted as f64 / p.tx_count as f64 >= REVERT_PRONE_SHARE
    {
        return CohortCall {
            cohort: Cohort::RevertProne,
            evidence: vec![format!(
                "{} of {} tx(s) reverted ({:.0}%)",
                p.reverted,
                p.tx_count,
                100.0 * p.reverted as f64 / p.tx_count as f64
            )],
        };
    }
    // Allocator: rebalances across many markets in both directions.
    let has_supply = p.actions.contains_key(&MorphoAction::Supply);
    let has_withdraw = p.actions.contains_key(&MorphoAction::Withdraw);
    if p.markets.len() >= ALLOCATOR_MARKETS && p.tx_count >= ALLOCATOR_TXS && has_supply && has_withdraw {
        return CohortCall {
            cohort: Cohort::CuratorAllocator,
            evidence: vec![
                format!("rebalances across {} markets in {} txs", p.markets.len(), p.tx_count),
                "supplies and withdraws in the window".to_string(),
            ],
        };
    }
    // Integrator: routes batched actions for many distinct position owners.
    if p.on_behalf_owners.len() >= INTEGRATOR_OWNERS && p.batch_txs * 2 >= p.tx_count.max(1) {
        return CohortCall {
            cohort: Cohort::BatchIntegrator,
            evidence: vec![
                format!("acts for {} distinct position owners", p.on_behalf_owners.len()),
                format!("{} of {} txs are batches", p.batch_txs, p.tx_count),
            ],
        };
    }
    // Whale supplier: priced supply-side flow above the floor.
    if p.supply_flow_usd >= WHALE_SUPPLY_USD {
        return CohortCall {
            cohort: Cohort::WhaleSupplier,
            evidence: vec![format!("${:.0} supplied (priced single-action flow)", p.supply_flow_usd)],
        };
    }
    // Serial borrower: repeated borrow demand across days.
    if borrows >= SERIAL_BORROWS && p.borrow_days.len() >= 2 {
        return CohortCall {
            cohort: Cohort::SerialBorrower,
            evidence: vec![format!("{borrows} borrows across {} day(s)", p.borrow_days.len())],
        };
    }
    if p.tx_count <= 2 {
        return CohortCall {
            cohort: Cohort::OneShot,
            evidence: vec![format!("{} tx(s) in window", p.tx_count)],
        };
    }
    CohortCall {
        cohort: Cohort::Regular,
        evidence: vec![format!(
            "{} txs, {} action(s), no dominant pattern",
            p.tx_count, total_actions
        )],
    }
}
