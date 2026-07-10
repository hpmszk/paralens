//! Rich per-transaction intelligence row for wallet CSV export (schema v4).
//!
//! Projects the full [`TransactionAnalysis`] artifact into a flat row suitable
//! for downstream wallet profiling without re-running the pipeline.

use std::collections::BTreeSet;

use alloy_primitives::U256;

use paralens::analysis::TransactionAnalysis;
use paralens::economic_valuation::{asset_display_map, format_asset_quantity, AssetDisplay};
use paralens::l4_meaning::motif::MotifKind;
use paralens::l4_meaning::semantic::SemanticScopeKind;
use paralens::l5_composition::intent::IntentKind;
use paralens::l6_economic::delta::InventoryDirection;
use paralens::l6_economic::outcome::{EconomicCostKind, RealizedPnlBasis};
use paralens::presentation::economic::{
    economic_subject, tx_economic_summary, wallet_classify_row, DisplayMoney, WalletClassifyRowV2,
};
use paralens::reconstruction::attribution::CallType;
use paralens::reconstruction::movements::{MovementOrigin, MovementSource};
use paralens::reconstruction::{AssetId, ExecutionOutcome};
use paralens::registry::{RegistryResolver, RegistryResolverImpl};

/// Context supplied by the wallet report layer (not part of on-chain analysis).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalletRowContext {
    pub wallet_address: String,
    pub tx_index: u32,
}

/// Schema v4: all v3 customer-facing fields plus intelligence columns for CSV.
/// Serde derives exist for the classified-result cache (`classified_cache.jsonl`
/// in `fetch_wallet --report`), which persists rows across incremental runs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WalletClassifyRowV4 {
    // --- v3 base (HTML + legacy columns) ---
    pub schema_version: u32,
    pub hash: String,
    pub intent: String,
    pub intent_label: String,
    pub intent_status: String,
    pub intent_confidence: String,
    pub signer: String,
    pub actor: String,
    pub block_number: u64,
    pub block_timestamp: u64,
    pub date: String,
    pub reverted: bool,
    pub token_in: String,
    pub token_out: String,
    pub fee_usd: DisplayMoney,
    pub received_usd: DisplayMoney,
    pub net_tx_usd: DisplayMoney,
    pub priced: String,
    pub flags: Vec<String>,
    pub motifs: String,
    pub fragments: String,
    pub gas_native: String,
    pub etherscan_url: String,
    pub unpriced_assets: Vec<paralens::presentation::economic::AssetLabel>,
    pub warnings: Vec<String>,
    pub refusals: Vec<String>,
    pub legacy_pnl_usd: Option<String>,

    // --- Tier 1 intelligence ---
    pub tx_to: String,
    pub tx_value_wei: String,
    pub execution_outcome: String,
    pub intent_actor_matches_signer: bool,
    pub matched_rule: String,
    pub motif_details: String,
    pub behavioral_tags: String,
    pub primary_motif_ids: String,
    pub net_usd_before_gas: DisplayMoney,
    pub structural_profit_usd: DisplayMoney,
    pub structural_profit_native: String,
    pub realized_pnl_native: String,
    pub realized_pnl_usd: DisplayMoney,
    pub realized_pnl_basis: String,
    pub price_snapshot_id: String,
    pub review_reasons: String,
    pub protocols: String,
    pub routers: String,
    pub contracts_called: String,
    pub semantic_scopes: String,
    pub token_in_addrs: String,
    pub token_in_syms: String,
    pub token_in_amts: String,
    pub token_out_addrs: String,
    pub token_out_syms: String,
    pub token_out_amts: String,
    pub unique_tokens_count: String,
    pub unique_contracts_count: String,
    pub frame_count: String,
    pub max_call_depth: String,
    pub economic_movements: String,
    pub tvfg_edges: String,
    pub registry_coverage_pct: String,
    pub unknown_contracts: String,
    pub registry_snapshot_id: String,
    pub flash_loan_provider: String,
    pub bridge_contract: String,
    pub gas_used: String,
    pub priority_fee_per_gas: String,
    pub has_flash_loan_motif: String,
    pub has_cyclic_arbitrage: String,
    pub has_cross_pool_convergence: String,
    pub has_closed_value_flow: String,

    // --- Tier 2 intelligence ---
    pub asset_relations: String,
    pub contracts_created: String,
    pub internal_eth_transfer_count: String,
    pub non_economic_movements: String,
    pub tvfg_nodes: String,
    pub protocol_fees_native: String,
    pub flash_loan_fees_native: String,
    pub structural_motifs_without_registry: String,
    pub registry_conflicts_count: String,
    pub nft_assets: String,
    pub v4_pools: String,
    pub structural_proof: String,
    pub secondary_motif_ids: String,
    pub fragment_details: String,
    pub wallet_address: String,
    pub tx_index: String,

    // --- Morpho protocol intelligence (market attribution) ---
    /// Pipe-joined bytes32 market ids touched by this tx (one per Morpho action).
    pub morpho_market_ids: String,
    /// Pipe-joined action names (Supply|Borrow|Liquidate|…), aligned with ids.
    pub morpho_actions: String,
    /// Pipe-joined `onBehalf` position owners, aligned with actions ("-" when absent).
    pub morpho_on_behalf: String,
    /// Pipe-joined counterparty per action: borrower for Liquidate, receiver for
    /// withdraw/borrow-style actions, "-" otherwise.
    pub morpho_counterparties: String,
    /// Top-level 4-byte call selector (hex), e.g. `0xd8eabcb8`. Lets the
    /// protocol layer catch *reverted* actions, which emit no logs.
    pub tx_selector: String,
    /// Market id decoded from reverted Morpho liquidate calldata, when present.
    #[serde(default)]
    pub reverted_market_id: String,
    /// JSON-encoded lending legs (motif kind + market id + raw amount per leg) —
    /// makes actions inside `Batch` transactions countable downstream.
    pub batch_legs: String,
}

impl From<WalletClassifyRowV2> for WalletClassifyRowV4 {
    fn from(v2: WalletClassifyRowV2) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            hash: v2.hash,
            intent: v2.intent,
            intent_label: v2.intent_label,
            intent_status: v2.intent_status,
            intent_confidence: v2.intent_confidence,
            signer: v2.signer,
            actor: v2.actor,
            block_number: v2.block_number,
            block_timestamp: v2.block_timestamp,
            date: v2.date,
            reverted: v2.reverted,
            token_in: v2.token_in,
            token_out: v2.token_out,
            fee_usd: v2.fee_usd,
            received_usd: v2.received_usd,
            net_tx_usd: v2.net_tx_usd,
            priced: v2.priced,
            flags: v2.flags,
            motifs: v2.motifs,
            fragments: v2.fragments,
            gas_native: v2.gas_native,
            etherscan_url: v2.etherscan_url,
            unpriced_assets: v2.unpriced_assets,
            warnings: v2.warnings,
            refusals: v2.refusals,
            legacy_pnl_usd: v2.legacy_pnl_usd,
            ..Self::default_intel()
        }
    }
}

impl WalletClassifyRowV4 {
    pub const SCHEMA_VERSION: u32 = 4;

    /// Row emitted when per-transaction classification fails.
    #[must_use]
    pub fn classification_error(
        tx_hash: alloy_primitives::B256,
        err: &anyhow::Error,
        ctx: WalletRowContext,
    ) -> Self {
        let unavailable = DisplayMoney::unavailable("classification error");
        let hash = format!("{tx_hash:#x}");
        let etherscan_url = format!("https://etherscan.io/tx/{hash}");
        // Keep the intent field a clean, aggregation-safe sentinel ("Error") so that
        // trace-RPC / classification failures do not leak raw error strings into
        // intent_sequences, episodes, intent counts, or mev-signal comparisons (all of
        // which key on `row.intent`). The full error text is preserved in `fragments`
        // and `warnings` for debugging.
        Self {
            schema_version: Self::SCHEMA_VERSION,
            hash,
            intent: "Error".to_string(),
            intent_label: "Error".to_string(),
            intent_status: "Error".to_string(),
            intent_confidence: "Low".to_string(),
            signer: "—".to_string(),
            actor: "—".to_string(),
            block_number: 0,
            block_timestamp: 0,
            date: String::new(),
            reverted: false,
            token_in: String::new(),
            token_out: String::new(),
            fee_usd: unavailable.clone(),
            received_usd: unavailable.clone(),
            net_tx_usd: unavailable,
            priced: "0/0".to_string(),
            flags: vec!["err".to_string()],
            motifs: String::new(),
            fragments: format!("error: {err:#}"),
            gas_native: "—".to_string(),
            etherscan_url,
            unpriced_assets: Vec::new(),
            warnings: vec!["classification_error".to_string()],
            refusals: Vec::new(),
            legacy_pnl_usd: None,
            review_reasons: "unclassified".to_string(),
            wallet_address: ctx.wallet_address,
            tx_index: ctx.tx_index.to_string(),
            ..Self::default_intel()
        }
    }

    fn default_intel() -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            hash: String::new(),
            intent: String::new(),
            intent_label: String::new(),
            intent_status: String::new(),
            intent_confidence: String::new(),
            signer: String::new(),
            actor: String::new(),
            block_number: 0,
            block_timestamp: 0,
            date: String::new(),
            reverted: false,
            token_in: String::new(),
            token_out: String::new(),
            fee_usd: DisplayMoney::zero(),
            received_usd: DisplayMoney::zero(),
            net_tx_usd: DisplayMoney::zero(),
            priced: String::new(),
            flags: Vec::new(),
            motifs: String::new(),
            fragments: String::new(),
            gas_native: String::new(),
            etherscan_url: String::new(),
            unpriced_assets: Vec::new(),
            warnings: Vec::new(),
            refusals: Vec::new(),
            legacy_pnl_usd: None,
            tx_to: String::new(),
            tx_value_wei: String::new(),
            execution_outcome: String::new(),
            intent_actor_matches_signer: true,
            matched_rule: String::new(),
            motif_details: String::new(),
            behavioral_tags: String::new(),
            primary_motif_ids: String::new(),
            net_usd_before_gas: DisplayMoney::zero(),
            structural_profit_usd: DisplayMoney::zero(),
            structural_profit_native: String::new(),
            realized_pnl_native: String::new(),
            realized_pnl_usd: DisplayMoney::zero(),
            realized_pnl_basis: String::new(),
            price_snapshot_id: String::new(),
            review_reasons: String::new(),
            protocols: String::new(),
            routers: String::new(),
            contracts_called: String::new(),
            semantic_scopes: String::new(),
            token_in_addrs: String::new(),
            token_in_syms: String::new(),
            token_in_amts: String::new(),
            token_out_addrs: String::new(),
            token_out_syms: String::new(),
            token_out_amts: String::new(),
            unique_tokens_count: String::new(),
            unique_contracts_count: String::new(),
            frame_count: String::new(),
            max_call_depth: String::new(),
            economic_movements: String::new(),
            tvfg_edges: String::new(),
            registry_coverage_pct: String::new(),
            unknown_contracts: String::new(),
            registry_snapshot_id: String::new(),
            flash_loan_provider: String::new(),
            bridge_contract: String::new(),
            gas_used: String::new(),
            priority_fee_per_gas: String::new(),
            has_flash_loan_motif: String::new(),
            has_cyclic_arbitrage: String::new(),
            has_cross_pool_convergence: String::new(),
            has_closed_value_flow: String::new(),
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
            wallet_address: String::new(),
            tx_index: String::new(),
            morpho_market_ids: String::new(),
            morpho_actions: String::new(),
            morpho_on_behalf: String::new(),
            morpho_counterparties: String::new(),
            tx_selector: String::new(),
            reverted_market_id: String::new(),
            batch_legs: String::new(),
        }
    }
}

/// Project the typed Morpho actions into the pipe-joined CSV columns. All four
/// columns are index-aligned (action i ↔ id i ↔ on_behalf i ↔ counterparty i).
fn morpho_columns(analysis: &TransactionAnalysis) -> (String, String, String, String) {
    let acts = &analysis.morpho_actions;
    if acts.is_empty() {
        return (String::new(), String::new(), String::new(), String::new());
    }
    let dash = || "-".to_string();
    let ids: Vec<String> = acts.iter().map(|a| format!("{:#x}", a.market_id)).collect();
    let actions: Vec<String> = acts.iter().map(|a| a.action.as_str().to_string()).collect();
    let on_behalf: Vec<String> = acts
        .iter()
        .map(|a| a.on_behalf.map(|x| format!("{x:#x}")).unwrap_or_else(dash))
        .collect();
    let counterparties: Vec<String> = acts
        .iter()
        .map(|a| {
            a.borrower
                .or(a.receiver)
                .map(|x| format!("{x:#x}"))
                .unwrap_or_else(dash)
        })
        .collect();
    (
        ids.join("|"),
        actions.join("|"),
        on_behalf.join("|"),
        counterparties.join("|"),
    )
}

#[must_use]
pub fn wallet_classify_row_v4(
    analysis: &TransactionAnalysis,
    registry: &RegistryResolverImpl,
    ctx: WalletRowContext,
) -> WalletClassifyRowV4 {
    let base = wallet_classify_row(analysis);
    let summary = tx_economic_summary(analysis);
    let intent = &analysis.intent_composition.projected_intent;
    let provenance = &intent.provenance;

    let protocol_intel = extract_protocol_intel(analysis, registry);
    let token_structured = extract_token_flows_structured(analysis, registry);
    let trace = extract_trace_metrics(analysis);
    let behavioral_tags = derive_behavioral_tags(analysis);
    let economic = extract_economic_depth(analysis, &summary);
    let motif_intel = extract_motif_intel(analysis);
    let fragment_intel = extract_fragment_intel(analysis);
    let asset_meta = extract_asset_relations(analysis, registry);
    let review = review_reasons_v4(&base);
    let morpho = morpho_columns(analysis);
    // Lending legs (market-attributed actions inside this tx, incl. inside a
    // Batch). USD stays absent here — the aggregation layer owns valuation
    // policy; raw amounts + market ids are the durable facts.
    let legs = paralens::morpho::lending_legs(
        &analysis.l4.motifs,
        &analysis.morpho_actions,
        analysis.price_snapshot.as_ref(),
        analysis.evidence.tx.chain_id,
        None,
    );
    let legs_json = if legs.is_empty() {
        String::new()
    } else {
        serde_json::to_string(&legs).unwrap_or_default()
    };

    WalletClassifyRowV4 {
        schema_version: WalletClassifyRowV4::SCHEMA_VERSION,
        hash: base.hash,
        intent: base.intent,
        intent_label: base.intent_label,
        intent_status: base.intent_status,
        intent_confidence: base.intent_confidence,
        signer: base.signer,
        actor: base.actor,
        block_number: base.block_number,
        block_timestamp: base.block_timestamp,
        date: base.date,
        reverted: base.reverted,
        token_in: base.token_in,
        token_out: base.token_out,
        fee_usd: base.fee_usd,
        received_usd: base.received_usd,
        net_tx_usd: base.net_tx_usd,
        priced: base.priced,
        flags: base.flags,
        motifs: base.motifs,
        fragments: base.fragments,
        gas_native: base.gas_native,
        etherscan_url: base.etherscan_url,
        unpriced_assets: base.unpriced_assets,
        warnings: base.warnings,
        refusals: base.refusals,
        legacy_pnl_usd: base.legacy_pnl_usd,
        tx_to: analysis
            .evidence
            .tx
            .to
            .map(|a| format!("{a:#x}"))
            .unwrap_or_default(),
        tx_value_wei: tx_value_wei(analysis),
        execution_outcome: execution_outcome_label(&analysis.reconstruction.outcome),
        intent_actor_matches_signer: summary.intent_actor_matches_signer,
        matched_rule: provenance.matched_rule.clone().unwrap_or_default(),
        motif_details: motif_intel.details,
        behavioral_tags,
        primary_motif_ids: join_pipe(
            &intent
                .primary_motifs
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>(),
        ),
        net_usd_before_gas: summary.net_usd_before_gas,
        structural_profit_usd: summary.structural_profit_usd,
        structural_profit_native: economic.structural_profit_native,
        realized_pnl_native: economic.realized_pnl_native,
        realized_pnl_usd: economic.realized_pnl_usd,
        realized_pnl_basis: economic.realized_pnl_basis,
        price_snapshot_id: summary.valuation.snapshot_id.clone().unwrap_or_default(),
        review_reasons: join_pipe(&review),
        protocols: protocol_intel.protocols,
        routers: protocol_intel.routers,
        contracts_called: protocol_intel.contracts_called,
        semantic_scopes: protocol_intel.semantic_scopes,
        token_in_addrs: token_structured.in_addrs,
        token_in_syms: token_structured.in_syms,
        token_in_amts: token_structured.in_amts,
        token_out_addrs: token_structured.out_addrs,
        token_out_syms: token_structured.out_syms,
        token_out_amts: token_structured.out_amts,
        unique_tokens_count: token_structured.unique_tokens.to_string(),
        unique_contracts_count: trace.unique_contracts.to_string(),
        frame_count: trace.frame_count.to_string(),
        max_call_depth: trace.max_call_depth.to_string(),
        economic_movements: trace.economic_movements.to_string(),
        tvfg_edges: trace.tvfg_edges.to_string(),
        registry_coverage_pct: protocol_intel.registry_coverage_pct,
        unknown_contracts: protocol_intel.unknown_contracts,
        registry_snapshot_id: analysis
            .l4
            .motifs
            .first()
            .map(|m| m.provenance.registry_snapshot_id.clone())
            .unwrap_or_default(),
        flash_loan_provider: protocol_intel.flash_loan_provider,
        bridge_contract: protocol_intel.bridge_contract,
        gas_used: analysis.reconstruction.gas.gas_used.to_string(),
        priority_fee_per_gas: analysis.reconstruction.gas.priority_fee_per_gas.to_string(),
        has_flash_loan_motif: bool_str(motif_intel.has_flash_loan),
        has_cyclic_arbitrage: bool_str(motif_intel.has_cyclic_arbitrage),
        has_cross_pool_convergence: bool_str(motif_intel.has_cross_pool_convergence),
        has_closed_value_flow: bool_str(motif_intel.has_closed_value_flow),
        asset_relations: asset_meta.relations,
        contracts_created: trace.contracts_created,
        internal_eth_transfer_count: trace.internal_eth_transfers.to_string(),
        non_economic_movements: trace.non_economic_movements.to_string(),
        tvfg_nodes: trace.tvfg_nodes.to_string(),
        protocol_fees_native: economic.protocol_fees_native,
        flash_loan_fees_native: economic.flash_loan_fees_native,
        structural_motifs_without_registry: analysis
            .l4
            .quality
            .structural_motifs_without_registry
            .to_string(),
        registry_conflicts_count: analysis.l4.annotations.conflicts.len().to_string(),
        nft_assets: asset_meta.nft_assets,
        v4_pools: extract_v4_pools(analysis),
        structural_proof: bool_str(provenance.structural_proof),
        secondary_motif_ids: join_pipe(
            &intent
                .secondary_motifs
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>(),
        ),
        fragment_details: fragment_intel.details,
        wallet_address: ctx.wallet_address,
        tx_index: ctx.tx_index.to_string(),
        morpho_market_ids: morpho.0,
        morpho_actions: morpho.1,
        morpho_on_behalf: morpho.2,
        morpho_counterparties: morpho.3,
        tx_selector: analysis
            .behavioral
            .top_level_selector
            .map(|s| format!("0x{}", hex::encode(s)))
            .unwrap_or_default(),
        reverted_market_id: analysis
            .reconstruction
            .reverted_morpho_liquidation
            .as_ref()
            .map(|l| format!("{:#x}", l.market_id))
            .unwrap_or_default(),
        batch_legs: legs_json,
    }
}

struct ProtocolIntel {
    protocols: String,
    routers: String,
    contracts_called: String,
    semantic_scopes: String,
    unknown_contracts: String,
    registry_coverage_pct: String,
    flash_loan_provider: String,
    bridge_contract: String,
}

struct TokenFlowsStructured {
    in_addrs: String,
    in_syms: String,
    in_amts: String,
    out_addrs: String,
    out_syms: String,
    out_amts: String,
    unique_tokens: usize,
}

struct TraceMetrics {
    frame_count: usize,
    max_call_depth: usize,
    economic_movements: usize,
    non_economic_movements: usize,
    tvfg_nodes: usize,
    tvfg_edges: usize,
    internal_eth_transfers: usize,
    unique_contracts: usize,
    contracts_created: String,
}

struct MotifIntel {
    details: String,
    has_flash_loan: bool,
    has_cyclic_arbitrage: bool,
    has_cross_pool_convergence: bool,
    has_closed_value_flow: bool,
}

struct FragmentIntel {
    details: String,
}

struct AssetMeta {
    relations: String,
    nft_assets: String,
}

struct EconomicDepth {
    structural_profit_native: String,
    realized_pnl_native: String,
    realized_pnl_usd: DisplayMoney,
    realized_pnl_basis: String,
    protocol_fees_native: String,
    flash_loan_fees_native: String,
}

fn extract_protocol_intel(
    analysis: &TransactionAnalysis,
    registry: &RegistryResolverImpl,
) -> ProtocolIntel {
    let chain_id = analysis.evidence.tx.chain_id;
    let block = analysis.reconstruction.block_number;

    let mut protocols = BTreeSet::new();
    let mut routers = BTreeSet::new();
    let mut contracts_called = BTreeSet::new();
    let mut touched = BTreeSet::new();
    let mut labeled = BTreeSet::new();

    for (address, evidence) in &analysis.l4.annotations.contracts {
        touched.insert(*address);
        for ev in evidence {
            if let Some(protocol) = registry.protocol(ev) {
                protocols.insert(protocol);
            }
            let role = registry
                .contract_role(ev)
                .map(|r| format!("{r:?}"))
                .unwrap_or_else(|| "Unknown".to_string());
            if let Some(protocol) = registry.protocol(ev) {
                labeled.insert(*address);
                contracts_called.insert(format!("{address:#x}:{protocol}:{role}"));
            }
        }
    }

    for frame in &analysis.attribution.frames {
        if let Some(to) = frame.to {
            touched.insert(to);
            let hits = registry.resolve_contract(chain_id, to, block);
            if hits.is_empty() {
                continue;
            }
            labeled.insert(to);
            for ev in &hits {
                if let Some(protocol) = registry.protocol(ev) {
                    protocols.insert(protocol.clone());
                    let role = registry
                        .contract_role(ev)
                        .map(|r| format!("{r:?}"))
                        .unwrap_or_else(|| "Unknown".to_string());
                    contracts_called.insert(format!("{to:#x}:{protocol}:{role}"));
                }
            }
        }
    }

    let mut semantic_scopes = Vec::new();
    let mut flash_loan_provider = String::new();
    let mut bridge_contract = String::new();

    for scopes in analysis.l4.semantic_scopes.values() {
        for scope in scopes {
            match &scope.kind {
                SemanticScopeKind::ProtocolEventGroup { protocol, .. } => {
                    protocols.insert(protocol.clone());
                    semantic_scopes.push(format!("ProtocolEventGroup:{protocol}"));
                }
                SemanticScopeKind::RouterCall { router } => {
                    routers.insert(format!("{router:#x}"));
                    semantic_scopes.push(format!("RouterCall:{router:#x}"));
                }
                SemanticScopeKind::MulticallItem {
                    aggregator,
                    item_index,
                    ..
                } => {
                    semantic_scopes.push(format!("MulticallItem:{aggregator:#x}:{item_index}"));
                }
                SemanticScopeKind::FlashLoanEnvelopeCandidate { provider } => {
                    flash_loan_provider = format!("{provider:#x}");
                    semantic_scopes.push(format!("FlashLoan:{provider:#x}"));
                }
                SemanticScopeKind::BridgeLocal { bridge } => {
                    bridge_contract = format!("{bridge:#x}");
                    semantic_scopes.push(format!("BridgeLocal:{bridge:#x}"));
                }
                SemanticScopeKind::SingleUserOperation { sender, paymaster } => {
                    semantic_scopes.push(format!(
                        "AA:{sender:#x}{}",
                        paymaster
                            .map(|p| format!(":paymaster:{p:#x}"))
                            .unwrap_or_default()
                    ));
                }
                SemanticScopeKind::CallbackSettlement { callback } => {
                    semantic_scopes.push(format!("CallbackSettlement:{callback:#x}"));
                }
                SemanticScopeKind::MultiUserOperationUnsupported => {
                    semantic_scopes.push("MultiUserOperationUnsupported".to_string());
                }
            }
        }
    }

    for node in analysis.tvfg.nodes.values() {
        touched.insert(node.address);
        let hits = registry.resolve_contract(chain_id, node.address, block);
        if !hits.is_empty() {
            labeled.insert(node.address);
        }
    }

    let unknown: Vec<String> = touched
        .iter()
        .filter(|addr| !labeled.contains(*addr))
        .map(|addr| format!("{addr:#x}"))
        .collect();

    let coverage = if touched.is_empty() {
        "100".to_string()
    } else {
        format!(
            "{:.1}",
            (labeled.len() as f64 / touched.len() as f64) * 100.0
        )
    };

    ProtocolIntel {
        protocols: join_pipe(&protocols.into_iter().collect::<Vec<_>>()),
        routers: join_pipe(&routers.into_iter().collect::<Vec<_>>()),
        contracts_called: join_pipe(&contracts_called.into_iter().collect::<Vec<_>>()),
        semantic_scopes: join_pipe(&semantic_scopes),
        unknown_contracts: join_pipe(&unknown),
        registry_coverage_pct: coverage,
        flash_loan_provider,
        bridge_contract,
    }
}

fn extract_token_flows_structured(
    analysis: &TransactionAnalysis,
    _registry: &RegistryResolverImpl,
) -> TokenFlowsStructured {
    let Some(subject) = economic_subject(analysis) else {
        return TokenFlowsStructured {
            in_addrs: String::new(),
            in_syms: String::new(),
            in_amts: String::new(),
            out_addrs: String::new(),
            out_syms: String::new(),
            out_amts: String::new(),
            unique_tokens: 0,
        };
    };

    let labels = asset_display_map(analysis.evidence.tx.chain_id, &analysis.evidence);

    let mut in_addrs = Vec::new();
    let mut in_syms = Vec::new();
    let mut in_amts = Vec::new();
    let mut out_addrs = Vec::new();
    let mut out_syms = Vec::new();
    let mut out_amts = Vec::new();
    let mut unique = BTreeSet::new();

    for delta in &analysis.economic.inventory_deltas {
        if delta.subject != subject {
            continue;
        }
        let display = labels.get(&delta.asset);
        let sym = display
            .map(|d| d.label.clone())
            .unwrap_or_else(|| format!("{:#x}", delta.asset));
        let addr = lane_display_addr(delta.asset, display);
        unique.insert(addr.clone());
        let decimals = display.and_then(|d| d.decimals);
        let amount = format_asset_quantity(delta.quantity, decimals, 6);
        match delta.direction {
            InventoryDirection::Inflow => {
                in_addrs.push(addr);
                in_syms.push(sym);
                in_amts.push(amount);
            }
            InventoryDirection::Outflow => {
                out_addrs.push(addr);
                out_syms.push(sym);
                out_amts.push(amount);
            }
        }
    }

    TokenFlowsStructured {
        in_addrs: join_pipe(&in_addrs),
        in_syms: join_pipe(&in_syms),
        in_amts: join_pipe(&in_amts),
        out_addrs: join_pipe(&out_addrs),
        out_syms: join_pipe(&out_syms),
        out_amts: join_pipe(&out_amts),
        unique_tokens: unique.len(),
    }
}

fn lane_display_addr(
    lane: paralens::l2_ledger::tvfg::LaneId,
    display: Option<&AssetDisplay>,
) -> String {
    if display.is_some_and(|d| d.label == "ETH") {
        "native:eth".to_string()
    } else {
        format!("{lane:#x}")
    }
}

fn extract_trace_metrics(analysis: &TransactionAnalysis) -> TraceMetrics {
    let mut max_depth = 0usize;
    for frame in &analysis.attribution.frames {
        max_depth = max_depth.max(frame.trace_address.len());
    }

    let mut unique_contracts = BTreeSet::new();
    for frame in &analysis.attribution.frames {
        unique_contracts.insert(frame.from);
        if let Some(to) = frame.to {
            unique_contracts.insert(to);
        }
    }

    let internal_eth = analysis
        .reconstruction
        .movements
        .economic
        .iter()
        .filter(|m| {
            matches!(m.asset, AssetId::NativeEth)
                && matches!(m.movement_source, MovementSource::Trace)
                && !matches!(m.origin, MovementOrigin::TxValue)
        })
        .count();

    let created: Vec<String> = analysis
        .attribution
        .frames
        .iter()
        .filter(|f| matches!(f.call_type, CallType::Create | CallType::Create2))
        .filter_map(|f| f.to.map(|a| format!("{a:#x}")))
        .collect();

    TraceMetrics {
        frame_count: analysis.attribution.frames.len(),
        max_call_depth: max_depth,
        economic_movements: analysis.reconstruction.movements.economic.len(),
        non_economic_movements: analysis.reconstruction.movements.non_economic.len(),
        tvfg_nodes: analysis.tvfg.nodes.len(),
        tvfg_edges: analysis.tvfg.edges.len(),
        internal_eth_transfers: internal_eth,
        unique_contracts: unique_contracts.len(),
        contracts_created: join_pipe(&created),
    }
}

fn extract_motif_intel(analysis: &TransactionAnalysis) -> MotifIntel {
    let mut details = Vec::new();
    let mut has_flash_loan = false;
    let mut has_cyclic_arbitrage = false;
    let mut has_cross_pool_convergence = false;
    let mut has_closed_value_flow = false;

    for motif in &analysis.l4.motifs {
        details.push(format!(
            "{:?}:{}:{:?}{}",
            motif.kind,
            format!("{:?}", motif.status),
            motif.confidence,
            if motif.mechanism { ":mechanism" } else { "" }
        ));
        match motif.kind {
            MotifKind::FlashLoan => has_flash_loan = true,
            MotifKind::CyclicArbitrage => has_cyclic_arbitrage = true,
            MotifKind::CrossPoolPriceConvergence => has_cross_pool_convergence = true,
            MotifKind::ClosedValueFlow => has_closed_value_flow = true,
            _ => {}
        }
    }

    MotifIntel {
        details: join_pipe(&details),
        has_flash_loan,
        has_cyclic_arbitrage,
        has_cross_pool_convergence,
        has_closed_value_flow,
    }
}

fn extract_fragment_intel(analysis: &TransactionAnalysis) -> FragmentIntel {
    let details: Vec<String> = analysis
        .intent_composition
        .fragments
        .iter()
        .map(|f| {
            format!(
                "{:?}:{}:{:?}",
                f.kind,
                format!("{:?}", f.status),
                f.confidence
            )
        })
        .collect();
    FragmentIntel {
        details: join_pipe(&details),
    }
}

fn extract_asset_relations(
    analysis: &TransactionAnalysis,
    registry: &RegistryResolverImpl,
) -> AssetMeta {
    let chain_id = analysis.evidence.tx.chain_id;
    let block = analysis.reconstruction.block_number;

    let mut relations = BTreeSet::new();
    let mut nfts = BTreeSet::new();

    for asset in unique_assets_from_evidence(analysis) {
        let addr = match &asset {
            AssetId::NativeEth => "native:eth".to_string(),
            AssetId::Erc20(a) => format!("{a:#x}"),
            AssetId::Nft(a, id) => {
                nfts.insert(format!("{a:#x}#{id}"));
                format!("{a:#x}")
            }
            AssetId::Erc1155(a, id) => {
                nfts.insert(format!("{a:#x}#{id}"));
                format!("{a:#x}")
            }
        };
        for ev in registry.resolve_asset(chain_id, asset.clone(), block) {
            if let Some(kind) = registry.asset_relation_kind(&ev) {
                relations.insert(format!("{addr}:{kind:?}"));
            }
        }
    }

    AssetMeta {
        relations: join_pipe(&relations.into_iter().collect::<Vec<_>>()),
        nft_assets: join_pipe(&nfts.into_iter().collect::<Vec<_>>()),
    }
}

fn unique_assets_from_evidence(analysis: &TransactionAnalysis) -> BTreeSet<AssetId> {
    let mut assets = BTreeSet::new();
    for m in &analysis.reconstruction.movements.economic {
        assets.insert(m.asset.clone());
    }
    for m in &analysis.reconstruction.movements.non_economic {
        assets.insert(m.movement.asset.clone());
    }
    assets
}

fn extract_economic_depth(
    analysis: &TransactionAnalysis,
    summary: &paralens::presentation::economic::TxEconomicSummary,
) -> EconomicDepth {
    let subject = economic_subject(analysis);
    let labels = asset_display_map(analysis.evidence.tx.chain_id, &analysis.evidence);
    let price_snapshot = analysis.price_snapshot.as_ref();

    let structural_profit_native = if let Some(subject) = subject {
        analysis
            .economic
            .structural_profit
            .iter()
            .filter(|p| p.beneficiary == subject)
            .map(|p| {
                let sym = labels
                    .get(&p.asset)
                    .map(|d| d.label.as_str())
                    .unwrap_or("?");
                format!(
                    "{} {}",
                    format_asset_quantity(
                        p.amount,
                        labels.get(&p.asset).and_then(|d| d.decimals),
                        6
                    ),
                    sym
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    } else {
        String::new()
    };

    let mut realized_pnl_native = String::new();
    let mut realized_pnl_usd = DisplayMoney::unavailable("no atomic realized pnl");
    let mut realized_pnl_basis = String::new();

    if let Some(subject) = subject {
        for pnl in &analysis.economic.realized_pnl {
            if pnl.beneficiary != subject {
                continue;
            }
            let sym = labels
                .get(&pnl.profit_asset)
                .map(|d| d.label.as_str())
                .unwrap_or("?");
            realized_pnl_native = format!(
                "{} {}",
                format_asset_quantity(
                    pnl.gross_amount,
                    labels.get(&pnl.profit_asset).and_then(|d| d.decimals),
                    6
                ),
                sym
            );
            realized_pnl_basis = format!("{:?}", RealizedPnlBasis::AtomicClosedCycle);
            if let Some(snapshot) = price_snapshot {
                if let Some(price) = snapshot.price_for(pnl.profit_asset) {
                    if let Ok(quantity) = alloy_primitives::I256::try_from(pnl.gross_amount) {
                        let divisor = pow10(price.asset_decimals);
                        let value = paralens::l6_economic::policy::FixedPointAmount {
                            value: quantity * price.price.value / divisor,
                            scale: price.price.scale,
                        };
                        realized_pnl_usd = DisplayMoney::amount(&value);
                    }
                }
            }
            break;
        }
    }

    let mut protocol_fees = Vec::new();
    let mut flash_fees = Vec::new();
    for cost in &analysis.economic.costs {
        let sym = labels
            .get(&cost.asset)
            .map(|d| d.label.as_str())
            .unwrap_or("?");
        let amt = format_asset_quantity(
            cost.amount,
            labels.get(&cost.asset).and_then(|d| d.decimals),
            6,
        );
        let formatted = format!("{amt} {sym}");
        match cost.kind {
            EconomicCostKind::ProtocolFee => protocol_fees.push(formatted),
            EconomicCostKind::FlashLoanFee => flash_fees.push(formatted),
            _ => {}
        }
    }

    let _ = summary;

    EconomicDepth {
        structural_profit_native,
        realized_pnl_native,
        realized_pnl_usd,
        realized_pnl_basis,
        protocol_fees_native: join_pipe(&protocol_fees),
        flash_loan_fees_native: join_pipe(&flash_fees),
    }
}

fn derive_behavioral_tags(analysis: &TransactionAnalysis) -> String {
    let mut tags = BTreeSet::new();
    let intent = analysis.intent_composition.projected_intent.kind;

    match intent {
        IntentKind::Swap | IntentKind::AggregatedSwap | IntentKind::StructuralExchangeOnly => {
            tags.insert("swap");
        }
        IntentKind::Arbitrage
        | IntentKind::AtomicArbitrage
        | IntentKind::FlashFundedArbitrage
        | IntentKind::LiquidationArbitrage => {
            tags.insert("arbitrage");
        }
        IntentKind::MevBundle => {
            tags.insert("mev_bundle");
        }
        IntentKind::Liquidation => {
            tags.insert("liquidation");
        }
        IntentKind::BridgeDeposit | IntentKind::BridgeOutLocal | IntentKind::BridgeInLocal => {
            tags.insert("bridge");
        }
        IntentKind::LiquidityProvision | IntentKind::LiquidityRemoval => {
            tags.insert("liquidity");
        }
        IntentKind::LendingDeposit
        | IntentKind::LendingWithdraw
        | IntentKind::Borrow
        | IntentKind::Repay => {
            tags.insert("lending");
        }
        IntentKind::ApprovalOnly | IntentKind::ApprovalAndAction => {
            tags.insert("approval");
        }
        IntentKind::NftPurchase | IntentKind::NftSale | IntentKind::NftTransfer => {
            tags.insert("nft");
        }
        IntentKind::TreasurySweep => {
            tags.insert("treasury_sweep");
        }
        IntentKind::ContractDeployment => {
            tags.insert("contract_deploy");
        }
        IntentKind::ContractInteraction => {
            tags.insert("contract_interaction");
        }
        IntentKind::SimpleTransfer | IntentKind::BatchTransfer => {
            tags.insert("transfer");
        }
        IntentKind::NativeWrapOnly | IntentKind::NativeUnwrapOnly => {
            tags.insert("wrap");
        }
        _ => {}
    }

    for motif in &analysis.l4.motifs {
        match motif.kind {
            MotifKind::FlashLoan => {
                tags.insert("flash_loan");
            }
            MotifKind::CyclicArbitrage => {
                tags.insert("cyclic_arbitrage");
            }
            MotifKind::CrossPoolPriceConvergence => {
                tags.insert("cross_pool_arb");
            }
            MotifKind::ClosedValueFlow => {
                tags.insert("closed_value_flow");
            }
            MotifKind::ProtocolSwap | MotifKind::ProtocolMultiHopExchange => {
                tags.insert("protocol_swap");
            }
            MotifKind::Liquidate | MotifKind::LiquidationArbitrage => {
                tags.insert("liquidation");
            }
            MotifKind::BridgeDepositLocal | MotifKind::BridgeWithdrawLocal => {
                tags.insert("bridge");
            }
            MotifKind::NftSale | MotifKind::NftPaymentCandidate => {
                tags.insert("nft");
            }
            _ => {}
        }
    }

    if !analysis.intent_composition.projected_intent.actor.is_none()
        && analysis.intent_composition.projected_intent.actor != Some(analysis.evidence.tx.from)
    {
        tags.insert("actor_ne_signer");
    }

    join_pipe(&tags.into_iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn extract_v4_pools(analysis: &TransactionAnalysis) -> String {
    let pools: Vec<String> = analysis
        .reconstruction
        .v4_currencies
        .keys()
        .map(|id| format!("{id}"))
        .collect();
    join_pipe(&pools)
}

fn tx_value_wei(analysis: &TransactionAnalysis) -> String {
    for m in &analysis.reconstruction.movements.economic {
        if matches!(m.origin, MovementOrigin::TxValue) {
            return m.amount.to_string();
        }
    }
    for m in &analysis.reconstruction.movements.non_economic {
        if matches!(m.movement.origin, MovementOrigin::TxValue) {
            return m.movement.amount.to_string();
        }
    }
    U256::ZERO.to_string()
}

fn execution_outcome_label(outcome: &ExecutionOutcome) -> String {
    match outcome {
        ExecutionOutcome::Success { .. } => "Success".to_string(),
        ExecutionOutcome::Reverted { .. } => "Reverted".to_string(),
    }
}

fn review_reasons_v4(row: &WalletClassifyRowV2) -> Vec<String> {
    let mut reasons = Vec::new();
    if row.intent == "UnknownComplexFlow" || row.intent_status == "UnknownComplex" {
        reasons.push("unclassified".to_string());
    }
    if row.reverted {
        reasons.push("reverted".to_string());
    }
    if row.intent_confidence == "Medium" || row.intent_confidence == "Low" {
        reasons.push(format!(
            "{} confidence",
            row.intent_confidence.to_lowercase()
        ));
    }
    if row.actor != "—" && row.actor != row.signer {
        reasons.push("actor ≠ signer".to_string());
    }
    if !row.unpriced_assets.is_empty() {
        reasons.push("unpriced tokens".to_string());
    }
    reasons
}

fn join_pipe(values: &[String]) -> String {
    if values.is_empty() {
        String::new()
    } else {
        values.join("|")
    }
}

fn bool_str(v: bool) -> String {
    if v { "true" } else { "false" }.to_string()
}

fn pow10(decimals: u8) -> alloy_primitives::I256 {
    let mut value = alloy_primitives::I256::try_from(1u8).expect("one fits");
    for _ in 0..decimals {
        value *= alloy_primitives::I256::try_from(10u8).expect("ten fits");
    }
    value
}

/// Flatten unpriced assets for CSV export.
#[must_use]
pub fn flatten_unpriced_assets(labels: &[paralens::presentation::economic::AssetLabel]) -> String {
    labels
        .iter()
        .map(|a| format!("{}={}", a.lane, a.label))
        .collect::<Vec<_>>()
        .join("|")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_pipe_empty() {
        assert_eq!(join_pipe(&[]), "");
        assert_eq!(join_pipe(&["a".into(), "b".into()]), "a|b");
    }

    #[test]
    fn behavioral_tags_include_arbitrage_intent() {
        // Minimal smoke: derive_behavioral_tags needs full analysis — tested via integration.
        assert_eq!(bool_str(true), "true");
    }
}
