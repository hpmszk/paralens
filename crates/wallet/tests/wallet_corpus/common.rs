//! Hermetic builders for the wallet corpus — construct classified rows in memory
//! (no RPC, no L0), the way `tests/reconciliation` builds map-backed truth.

use paralens_txn::presentation::economic::DisplayMoney;
use paralens_wallet::presentation::intel_row::WalletClassifyRowV4;
use paralens_wallet::presentation::report::ReportMeta;

/// A fully-defaulted classified row keyed by `(block, idx)`. Every field the
/// wallet engine reads is present; builder methods below tweak the meaningful
/// ones per scenario.
#[must_use]
pub fn base_row(signer: &str, block: u64, idx: u32, intent: &str) -> WalletClassifyRowV4 {
    WalletClassifyRowV4 {
        schema_version: 4,
        hash: format!("0x{:062x}{:02x}", block, idx as u8),
        intent: intent.to_string(),
        intent_label: intent.to_string(),
        intent_status: "Proven".to_string(),
        intent_confidence: "High".to_string(),
        signer: signer.to_string(),
        actor: signer.to_string(),
        block_number: block,
        block_timestamp: 1_700_000_000 + block,
        date: "2023-11-14".to_string(),
        reverted: false,
        token_in: String::new(),
        token_out: String::new(),
        fee_usd: DisplayMoney::zero(),
        received_usd: DisplayMoney::zero(),
        net_tx_usd: DisplayMoney::zero(),
        priced: "2/2".to_string(),
        flags: vec![],
        motifs: String::new(),
        fragments: String::new(),
        gas_native: String::new(),
        etherscan_url: String::new(),
        unpriced_assets: Vec::new(),
        warnings: Vec::new(),
        refusals: Vec::new(),
        legacy_pnl_usd: None,
        protocols: "Uniswap".to_string(),
        routers: "0xrouter".to_string(),
        contracts_called: String::new(),
        semantic_scopes: String::new(),
        token_in_syms: "WETH".to_string(),
        token_in_amts: "1".to_string(),
        token_in_addrs: String::new(),
        token_out_syms: "USDC".to_string(),
        token_out_amts: "1000".to_string(),
        token_out_addrs: String::new(),
        unique_tokens_count: "2".to_string(),
        unique_contracts_count: "10".to_string(),
        frame_count: "20".to_string(),
        max_call_depth: "5".to_string(),
        economic_movements: "8".to_string(),
        tvfg_edges: String::new(),
        registry_coverage_pct: String::new(),
        unknown_contracts: String::new(),
        registry_snapshot_id: String::new(),
        flash_loan_provider: String::new(),
        bridge_contract: String::new(),
        gas_used: "150000".to_string(),
        priority_fee_per_gas: String::new(),
        has_flash_loan_motif: "false".to_string(),
        has_cyclic_arbitrage: "false".to_string(),
        has_cross_pool_convergence: "false".to_string(),
        has_closed_value_flow: "false".to_string(),
        asset_relations: String::new(),
        contracts_created: String::new(),
        internal_eth_transfer_count: String::new(),
        non_economic_movements: String::new(),
        tvfg_nodes: String::new(),
        protocol_fees_native: String::new(),
        flash_loan_fees_native: String::new(),
        structural_motifs_without_registry: String::new(),
        registry_conflicts_count: String::new(),
        nft_assets: String::new(),
        v4_pools: String::new(),
        structural_proof: String::new(),
        secondary_motif_ids: String::new(),
        fragment_details: String::new(),
        wallet_address: signer.to_string(),
        tx_index: idx.to_string(),
        morpho_market_ids: String::new(),
        morpho_actions: String::new(),
        morpho_on_behalf: String::new(),
        morpho_counterparties: String::new(),
        tx_selector: String::new(),
        reverted_market_id: String::new(),
        batch_legs: String::new(),
        tx_to: "0xbot".to_string(),
        tx_value_wei: String::new(),
        execution_outcome: "Success".to_string(),
        intent_actor_matches_signer: true,
        matched_rule: String::new(),
        motif_details: String::new(),
        behavioral_tags: "swap".to_string(),
        primary_motif_ids: String::new(),
        net_usd_before_gas: DisplayMoney::zero(),
        structural_profit_usd: DisplayMoney::zero(),
        structural_profit_native: String::new(),
        realized_pnl_native: String::new(),
        realized_pnl_usd: DisplayMoney::zero(),
        realized_pnl_basis: String::new(),
        price_snapshot_id: String::new(),
        review_reasons: String::new(),
    }
}

/// Mark a row as executed by a controller distinct from the signer (the MEV
/// searcher / bot pattern).
#[must_use]
pub fn with_actor_ne_signer(mut row: WalletClassifyRowV4, actor: &str) -> WalletClassifyRowV4 {
    row.actor = actor.to_string();
    row.intent_actor_matches_signer = false;
    row
}

/// Mark a row as carrying a cyclic-arbitrage structural signal.
#[must_use]
pub fn with_cyclic_arb(mut row: WalletClassifyRowV4) -> WalletClassifyRowV4 {
    row.has_cyclic_arbitrage = "true".to_string();
    row.has_closed_value_flow = "true".to_string();
    row
}

/// Build a searcher-shaped wallet: `n` single-tx blocks, actor ≠ signer, cyclic
/// arb present — the fixture W4 pins.
#[must_use]
pub fn searcher_rows(signer: &str, actor: &str, n: u64) -> Vec<WalletClassifyRowV4> {
    (0..n)
        .map(|i| {
            let row = base_row(signer, 1_000 + i, i as u32, "Arbitrage");
            with_cyclic_arb(with_actor_ne_signer(row, actor))
        })
        .collect()
}

#[must_use]
pub fn meta(wallet: &str) -> ReportMeta {
    ReportMeta {
        wallet: wallet.to_string(),
        chain: "ethereum".to_string(),
        generated: "2026-07-11".to_string(),
    }
}

/// Replay records for a levered position on one venue: supply, then borrow
/// against it, then supply again.
///
/// Built from `PositionDelta`s the way L6 now emits them for a lending or
/// leveraged intent — a `LendingPosition` delta and a `DebtPosition` delta,
/// each carrying its own quantity and a shared venue.
#[must_use]
pub fn levered_records(
    wallet: alloy_primitives::Address,
    venue: alloy_primitives::B256,
) -> Vec<paralens_wallet::position_accounting::ReplayRecord> {
    use alloy_primitives::{B256, I256};
    use paralens_txn::l6_economic::outcome::{TransactionEconomicOutcome, TransactionOutcomeKind};
    use paralens_txn::l6_economic::policy::EconomicPolicy;
    use paralens_txn::l6_economic::position_delta::{
        AssetDelta, DebtDelta, PositionDelta, PositionEffect, PositionKey, PositionKind,
        PositionSource,
    };
    use paralens_wallet::position_accounting::ReplayRecord;

    let asset = B256::repeat_byte(0xaa);
    let build = |block: u64, kind: PositionKind, signed: i64| {
        let quantity = I256::try_from(signed).expect("i256");
        let is_debt = matches!(kind, PositionKind::DebtPosition);
        ReplayRecord {
            chain_id: 1,
            block_number: block,
            block_hash: B256::repeat_byte(block as u8),
            tx_index: 0,
            report_hash: format!("levered-{block}"),
            outcome: TransactionEconomicOutcome {
                kind: TransactionOutcomeKind::ValueAndPositionDeltas,
                subject: Some(wallet),
                inventory_deltas: Vec::new(),
                position_deltas: vec![PositionDelta {
                    subject: Some(wallet),
                    key: PositionKey {
                        scope_id: 0,
                        kind,
                        source: PositionSource::Intent(0),
                    },
                    effect: PositionEffect::Modify,
                    asset_deltas: if is_debt {
                        Vec::new()
                    } else {
                        vec![AssetDelta {
                            asset,
                            signed_quantity: quantity,
                        }]
                    },
                    debt_deltas: if is_debt {
                        vec![DebtDelta {
                            asset,
                            signed_quantity: quantity,
                        }]
                    } else {
                        Vec::new()
                    },
                    venue: Some(venue),
                    evidence: Vec::new(),
                }],
                structural_profit: Vec::new(),
                costs: Vec::new(),
                priced_deltas: Vec::new(),
                realized_pnl: Vec::new(),
                unsupported_accounting_claims: Vec::new(),
                refusals: Vec::new(),
                policy: EconomicPolicy::default(),
            },
        }
    };

    vec![
        build(1_000, PositionKind::LendingPosition, 1_000_000),
        build(1_001, PositionKind::DebtPosition, 700_000),
        build(1_002, PositionKind::LendingPosition, 700_000),
    ]
}
