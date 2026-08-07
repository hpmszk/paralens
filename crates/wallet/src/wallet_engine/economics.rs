//! L10 — wallet economics: realized PnL and **sellable** unrealized PnL as plain
//! numbers, so the classifier and the smart-money ranking can compare wallets.
//!
//! The customer-facing [`compute_portfolio_pnl`](crate::presentation::report::compute_portfolio_pnl)
//! returns formatted [`DisplayMoney`] and marks open lots at their raw price.
//! Ranking needs two things that differs from: numeric values, and a mark that
//! has passed the liquidity **haircut** so phantom value from thin/manipulated
//! pools cannot inflate a wallet's standing (correctness gate G3). This module
//! replays the same FIFO engine but reads the sellable figure and converts to
//! `f64`.

use std::collections::BTreeMap;

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};

use paralens::l2_ledger::tvfg::LaneId;
use paralens::l6_economic::policy::{FixedPointAmount, PinnedPrice};

use crate::position_accounting::policy::{AccountingPolicy, LotSelectionMethod, MarkPolicy};
use crate::position_accounting::replay::{ReplayEngine, ReplayRecord};
use crate::position_accounting::valuation::ValuationSnapshot;
use crate::position_accounting::{
    unrealized_pnl_for_subject_sellable, AccountingSubject, InMemoryPositionStore, LotReplayEngine,
};

/// Numeric wallet economics over the analyzed window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletEconomics {
    /// Realized PnL in USD from disposals matched to acquisitions in the window.
    /// `None` when no priced disposals occurred.
    pub realized_usd: Option<f64>,
    /// Sellable (liquidity-haircut) unrealized PnL of open inventory, marked to
    /// the latest on-chain prices. `None` when there is no priced open inventory.
    pub unrealized_sellable_usd: Option<f64>,
    /// Number of disposals that produced a valued realized figure.
    pub realized_disposals: usize,
    /// `realized + sellable-unrealized`, when at least one leg is priced. The
    /// figure the leaderboard ranks on — never raw unrealized.
    pub total_pnl_usd: Option<f64>,
}

impl WalletEconomics {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            realized_usd: None,
            unrealized_sellable_usd: None,
            realized_disposals: 0,
            total_pnl_usd: None,
        }
    }
}

/// Replay `records` under FIFO and compute realized + sellable-unrealized PnL for
/// `wallet`. `latest_prices` is the most recent pinned price per asset lane, used
/// to mark open lots.
#[must_use]
pub fn compute_wallet_economics(
    wallet: Address,
    chain_id: u64,
    mut records: Vec<ReplayRecord>,
    latest_prices: BTreeMap<LaneId, PinnedPrice>,
) -> WalletEconomics {
    if records.is_empty() {
        return WalletEconomics::empty();
    }

    records.sort_by(|a, b| {
        (a.block_number, a.tx_index, &a.report_hash).cmp(&(
            b.block_number,
            b.tx_index,
            &b.report_hash,
        ))
    });

    let policy = AccountingPolicy {
        policy_id: "wallet-engine-fifo".into(),
        lot_selection: LotSelectionMethod::Fifo,
        mark_policy: MarkPolicy::MarkToMarket,
    };
    let mut store = InMemoryPositionStore::new();
    let mut engine = LotReplayEngine::new();
    let last_block = records.last().map(|r| r.block_number).unwrap_or(0);
    for record in &records {
        let _ = engine.apply_report(&mut store, &policy, record);
    }

    let realized = engine.realized_pnl_for(wallet).as_ref().map(fixed_to_f64);
    let realized_disposals = engine
        .realized_events()
        .iter()
        .filter(|e| e.subject == wallet && e.realized_pnl.is_some())
        .count();

    let subject = AccountingSubject {
        chain_id,
        address: wallet,
    };
    let snapshot = ValuationSnapshot {
        snapshot_id: "wallet-engine-latest".into(),
        chain_id,
        block_number: last_block,
        prices: latest_prices,
    };
    let unrealized_sellable = unrealized_pnl_for_subject_sellable(&store, &subject, &snapshot)
        .as_ref()
        .map(fixed_to_f64);

    let total_pnl_usd = match (realized, unrealized_sellable) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };

    WalletEconomics {
        realized_usd: realized,
        unrealized_sellable_usd: unrealized_sellable,
        realized_disposals,
        total_pnl_usd,
    }
}

/// Convert a fixed-point USD amount to `f64`. USD magnitudes and scales
/// (≤ 18) are comfortably inside `f64` range; parsing the decimal string keeps
/// the sign and avoids an `I256 → i128` overflow path for pathological values.
fn fixed_to_f64(a: &FixedPointAmount) -> f64 {
    let raw: f64 = a.value.to_string().parse().unwrap_or(0.0);
    raw / 10f64.powi(a.scale as i32)
}
