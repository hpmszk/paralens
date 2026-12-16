//! Portfolio-level realized and unrealized PnL for the wallet report.
//!
//! This is the wiring between the multi-transaction accounting engine
//! ([`crate::position_accounting`]) and the customer-facing report. It replays a
//! wallet's finalized L6 outcomes in block order, then reads back the wallet's
//! realized PnL (from disposal matching) and unrealized PnL (open lots marked to
//! the latest on-chain prices).

use std::collections::BTreeMap;

use alloy_primitives::Address;

use crate::position_accounting::event::RealizationEvent;
use crate::position_accounting::policy::{AccountingPolicy, LotSelectionMethod, MarkPolicy};
use crate::position_accounting::replay::{ReplayEngine, ReplayRecord};
use crate::position_accounting::valuation::ValuationSnapshot;
use crate::position_accounting::{
    unrealized_pnl_for_subject, AccountingSubject, InMemoryPositionStore, LotReplayEngine,
};
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::policy::PinnedPrice;
use paralens_txn::presentation::economic::DisplayMoney;

/// Customer-facing portfolio PnL for one wallet over the analyzed window.
#[derive(Debug, Clone)]
pub struct PortfolioPnl {
    /// Realized PnL from disposals matched to acquisitions in the window.
    pub realized_usd: DisplayMoney,
    /// Unrealized PnL of open lots marked to the latest on-chain prices.
    pub unrealized_usd: DisplayMoney,
    /// Number of the wallet's disposals that produced a valued realized figure.
    pub realized_disposals: usize,
    /// The wallet's realization events, in replay order — the durable evidence
    /// behind `realized_usd`. Events with `cost_basis: None` are pre-window
    /// lots (no basis in window), kept honest rather than zero-filled.
    pub realized_events: Vec<RealizationEvent>,
    /// Honest caveat about the bounded window / cost-basis method.
    pub note: String,
}

/// Replay `records` (a wallet's finalized outcomes, any order) and compute the
/// wallet's realized and unrealized PnL. `latest_prices` is the most recent
/// pinned price seen per asset lane, used to mark open lots to market.
#[must_use]
pub fn compute_portfolio_pnl(
    wallet: Address,
    chain_id: u64,
    mut records: Vec<ReplayRecord>,
    latest_prices: BTreeMap<LaneId, PinnedPrice>,
) -> PortfolioPnl {
    // Deterministic chronological order.
    records.sort_by(|a, b| {
        (a.block_number, a.tx_index, &a.report_hash).cmp(&(
            b.block_number,
            b.tx_index,
            &b.report_hash,
        ))
    });

    let policy = AccountingPolicy {
        policy_id: "wallet-report-fifo".into(),
        lot_selection: LotSelectionMethod::Fifo,
        mark_policy: MarkPolicy::MarkToMarket,
    };
    let mut store = InMemoryPositionStore::new();
    let mut engine = LotReplayEngine::new();
    let last_block = records
        .last()
        .map(|record| record.block_number)
        .unwrap_or(0);
    for record in &records {
        // The in-memory store is infallible; ignore the cursor.
        let _ = engine.apply_report(&mut store, &policy, record);
    }

    let subject = AccountingSubject {
        chain_id,
        address: wallet,
    };
    let realized = engine.realized_pnl_for(wallet);
    let realized_disposals = engine
        .realized_events()
        .iter()
        .filter(|event| event.subject == wallet && event.realized_pnl.is_some())
        .count();
    let realized_events: Vec<RealizationEvent> = engine
        .realized_events()
        .iter()
        .filter(|event| event.subject == wallet)
        .cloned()
        .collect();

    let snapshot = ValuationSnapshot {
        snapshot_id: "wallet-latest-prices".into(),
        chain_id,
        block_number: last_block,
        prices: latest_prices,
    };
    let unrealized = unrealized_pnl_for_subject(&store, &subject, &snapshot);

    PortfolioPnl {
        realized_usd: realized
            .as_ref()
            .map(DisplayMoney::amount)
            .unwrap_or_else(|| DisplayMoney::unavailable("no priced disposals in window")),
        unrealized_usd: unrealized
            .as_ref()
            .map(DisplayMoney::amount)
            .unwrap_or_else(|| DisplayMoney::unavailable("no priced open inventory")),
        realized_disposals,
        realized_events,
        note: "FIFO cost basis over the analyzed transactions only — lots acquired \
               before this window carry no basis, so realized PnL on them reads as \
               full proceeds. Unrealized PnL marks open lots to the latest on-chain price."
            .into(),
    }
}

/// Merge a transaction's pinned prices into the running latest-price map,
/// keeping the entry with the highest `as_of_block` per lane.
pub fn merge_latest_prices(
    latest: &mut BTreeMap<LaneId, PinnedPrice>,
    prices: &BTreeMap<LaneId, PinnedPrice>,
) {
    for (lane, price) in prices {
        match latest.get(lane) {
            Some(existing) if existing.as_of_block >= price.as_of_block => {}
            _ => {
                latest.insert(*lane, price.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{B256, I256, U256};
    use paralens_txn::l2_ledger::tvfg::AssetKind;
    use paralens_txn::l6_economic::delta::{InventoryDelta, InventoryDirection};
    use paralens_txn::l6_economic::outcome::{
        PricedDelta, TransactionEconomicOutcome, TransactionOutcomeKind,
    };
    use paralens_txn::l6_economic::policy::{EconomicPolicy, FixedPointAmount, PriceConfidence};

    fn usd(dollars: i64) -> FixedPointAmount {
        FixedPointAmount {
            value: I256::try_from(dollars * 100_000_000).unwrap(),
            scale: 8,
        }
    }

    fn priced(subject: Address, asset: LaneId, signed: i64, value_usd: i64) -> PricedDelta {
        PricedDelta {
            inventory_delta: InventoryDelta {
                subject,
                node_id: 0,
                scope_id: None,
                asset,
                asset_kind: AssetKind::Erc20,
                quantity: U256::from(signed.unsigned_abs()),
                signed_quantity: I256::try_from(signed).unwrap(),
                direction: if signed >= 0 {
                    InventoryDirection::Inflow
                } else {
                    InventoryDirection::Outflow
                },
                edge_ids: Vec::new(),
                evidence: Vec::new(),
            },
            quote_asset: B256::repeat_byte(0xff),
            unit_price: usd(1),
            quote_value: Some(usd(value_usd)),
            price_source_id: "test".into(),
            price_snapshot_id: "test".into(),
            price_confidence: PriceConfidence::High,
        }
    }

    fn record(block: u64, deltas: Vec<PricedDelta>) -> ReplayRecord {
        ReplayRecord {
            chain_id: 1,
            block_number: block,
            block_hash: B256::ZERO,
            tx_index: 0,
            report_hash: format!("0x{block:064x}"),
            outcome: TransactionEconomicOutcome {
                kind: TransactionOutcomeKind::ValueAndPositionDeltas,
                subject: Some(
                    deltas
                        .first()
                        .map(|d| d.inventory_delta.subject)
                        .unwrap_or_default(),
                ),
                inventory_deltas: deltas.iter().map(|d| d.inventory_delta.clone()).collect(),
                position_deltas: Vec::new(),
                structural_profit: Vec::new(),
                costs: Vec::new(),
                priced_deltas: deltas,
                realized_pnl: Vec::new(),
                unsupported_accounting_claims: Vec::new(),
                refusals: Vec::new(),
                policy: EconomicPolicy::default(),
            },
        }
    }

    #[test]
    fn computes_realized_and_unrealized_for_wallet() {
        let wallet = Address::repeat_byte(0x11);
        let token = B256::repeat_byte(0xaa);
        // Buy 20 @ $1 ($20). Sell 10 for $15 (FIFO basis $10 => +$5 realized).
        let records = vec![
            record(1, vec![priced(wallet, token, 20, 20)]),
            record(2, vec![priced(wallet, token, -10, -15)]),
        ];
        // Mark remaining 10 units at $2 => market $20, basis $10 => +$10 unrealized.
        let mut latest = BTreeMap::new();
        latest.insert(
            token,
            PinnedPrice {
                asset: token,
                quote_asset: B256::repeat_byte(0xff),
                asset_decimals: 0,
                price: FixedPointAmount {
                    value: I256::try_from(200_000_000i64).unwrap(),
                    scale: 8,
                },
                source_id: "test".into(),
                as_of_block: 2,
                confidence: PriceConfidence::High,
                liquidity_usd: None,
            },
        );

        let pnl = compute_portfolio_pnl(wallet, 1, records, latest);
        assert_eq!(pnl.realized_usd.text, "$5");
        assert_eq!(pnl.unrealized_usd.text, "$10");
        assert_eq!(pnl.realized_disposals, 1);
    }

    #[test]
    fn merge_latest_prices_keeps_freshest() {
        let lane = B256::repeat_byte(0x01);
        let price_at = |block: u64| PinnedPrice {
            asset: lane,
            quote_asset: B256::repeat_byte(0xff),
            asset_decimals: 0,
            price: FixedPointAmount {
                value: I256::try_from(block as i64).unwrap(),
                scale: 8,
            },
            source_id: "test".into(),
            as_of_block: block,
            confidence: PriceConfidence::High,
            liquidity_usd: None,
        };
        let mut latest = BTreeMap::new();
        merge_latest_prices(&mut latest, &BTreeMap::from([(lane, price_at(5))]));
        merge_latest_prices(&mut latest, &BTreeMap::from([(lane, price_at(2))]));
        assert_eq!(latest.get(&lane).unwrap().as_of_block, 5);
        merge_latest_prices(&mut latest, &BTreeMap::from([(lane, price_at(9))]));
        assert_eq!(latest.get(&lane).unwrap().as_of_block, 9);
    }
}
