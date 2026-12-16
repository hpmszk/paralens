//! Replay a wallet's economic outcomes through the position-accounting engine and
//! reconcile the resulting computed balances against on-chain truth.
//!
//! This is the bridge between the two halves of the harness: the engine's
//! deterministic lot replay (which yields a per-asset computed balance) and the
//! [`super::drift`] detector (which compares that balance to chain state). The
//! `reconcile` bin drives this over a real wallet's full history; the
//! reconciliation test drives it over a committed fixture.

use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};
use anyhow::{anyhow, Result};

use crate::position_accounting::{
    replay_all, AccountingPolicy, AccountingSubject, InMemoryPositionStore, LotReplayEngine,
    LotSelectionMethod, MarkPolicy, PositionStore, ReplayRecord, VecReportSource,
};
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::reconstruction::AssetId;

use super::drift::{reconcile, Drift, TokenClass};
use super::truth::BalanceTruth;

/// The default reconciliation accounting policy: FIFO lots, mark-to-market. The
/// cost-basis method does not affect *balances* (only realized PnL), so any
/// method reconciles identically; FIFO is the wallet-report default.
#[must_use]
pub fn fifo_policy() -> AccountingPolicy {
    AccountingPolicy {
        policy_id: "reconciliation-fifo-v1".into(),
        lot_selection: LotSelectionMethod::Fifo,
        mark_policy: MarkPolicy::MarkToMarket,
    }
}

/// Replay `records` (a subject's classified outcomes, oldest first) through the
/// position-accounting engine and return the resulting per-lane computed balance.
pub fn replay_computed_balances(
    subject: Address,
    chain_id: u64,
    records: Vec<ReplayRecord>,
    policy: &AccountingPolicy,
) -> Result<BTreeMap<LaneId, U256>> {
    let mut engine = LotReplayEngine::new();
    let mut store = InMemoryPositionStore::new();
    let mut source = VecReportSource::new(records);
    replay_all(&mut engine, &mut store, policy, &mut source)
        .map_err(|e| anyhow!("position replay failed: {e:?}"))?;
    let accounts = store
        .inventory_accounts(&AccountingSubject {
            chain_id,
            address: subject,
        })
        .map_err(|e| anyhow!("read inventory accounts: {e:?}"))?;
    Ok(accounts.into_iter().map(|a| (a.asset, a.balance)).collect())
}

/// Full reconcile: replay `records`, then compare computed balances to on-chain
/// truth at `block`. Returns ranked drifts (empty = the wallet reconciles).
#[allow(clippy::too_many_arguments)]
pub async fn reconcile_wallet(
    subject: Address,
    chain_id: u64,
    block: u64,
    records: Vec<ReplayRecord>,
    lane_assets: &BTreeMap<LaneId, AssetId>,
    policy: &AccountingPolicy,
    truth: &dyn BalanceTruth,
    classifier: &dyn TokenClass,
    epsilon: U256,
) -> Result<Vec<Drift>> {
    let computed = replay_computed_balances(subject, chain_id, records, policy)?;
    reconcile(
        subject,
        block,
        &computed,
        lane_assets,
        truth,
        classifier,
        epsilon,
    )
    .await
}
