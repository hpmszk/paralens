//! Single-transaction structured report.
//!
//! A canonical, machine-ingestible projection of a [`TransactionAnalysis`] for
//! one transaction. Organized curated-summary-first (classification + economics)
//! with drill-down detail (inventory deltas, motifs, attribution, pipeline
//! stats) underneath, so the JSON reads top-to-bottom for a human while staying
//! fully typed for downstream systems.
//!
//! This is a pure projection over already-computed data — no engine work and no
//! extra RPC. It reuses the presentation/valuation helpers that already back the
//! wallet report path.

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};

use crate::analysis::TransactionAnalysis;
use crate::economic_valuation::{
    asset_display_map, format_asset_quantity, realized_pnl_net_quote_value,
    realized_pnl_total_gross_quote_value, total_cost_quote_value, AssetDisplay,
};
use crate::l2_ledger::tvfg::LaneId;
use crate::l6_economic::policy::PriceSnapshot;
use crate::presentation::economic::{
    subject_token_flows, tx_economic_summary, DisplayMoney, TxWarning, ValuationState,
};
use crate::presentation::report::intent_label;
use crate::reconstruction::ExecutionOutcome;

/// Current `TxReport` schema version. Bump on any breaking field change.
pub const TX_REPORT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxReport {
    pub schema_version: u32,
    pub chain: ChainInfo,
    pub tx: TxInfo,
    pub execution: ExecutionInfo,
    /// Curated headline: what this transaction did and who did it.
    pub classification: Classification,
    /// Curated headline: the money story for the elected economic subject.
    pub economics: Economics,
    // ── drill-down ──
    pub inventory_deltas: Vec<InventoryDeltaRow>,
    pub position_effects: Vec<PositionEffectRow>,
    pub motifs: Vec<MotifRow>,
    pub attribution: AttributionInfo,
    pub pipeline_stats: PipelineStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainInfo {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxInfo {
    pub hash: String,
    pub block_number: u64,
    /// Transaction signer (`tx.from`).
    pub signer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub etherscan_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionInfo {
    /// "Success" or "Reverted".
    pub outcome: String,
    pub reverted: bool,
    pub gas_used: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_fee_per_gas: Option<String>,
    pub priority_fee_per_gas: String,
    /// Total gas cost to the payer in native wei.
    pub gas_cost_native: String,
    pub gas_cost_usd: DisplayMoney,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Classification {
    /// Raw intent enum name, e.g. "Swap".
    pub intent_kind: String,
    /// Customer-facing label, e.g. "Swap (via aggregator)".
    pub intent_label: String,
    pub status: String,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    pub actor_matches_signer: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_version: Option<u32>,
    pub structural_proof: bool,
    pub fragments: Vec<FragmentRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentRow {
    pub kind: String,
    pub status: String,
    pub confidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Economics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub fee_usd: DisplayMoney,
    /// Gross USD value of priced inflows to the subject (NOT a net gain).
    pub inflow_usd: DisplayMoney,
    pub net_usd_before_gas: DisplayMoney,
    pub net_usd_after_gas: DisplayMoney,
    /// Human-readable "amount SYMBOL" inflows to the subject, joined with ", ".
    pub token_in: String,
    pub token_out: String,
    pub structural_profit_usd: DisplayMoney,
    pub realized_pnl: RealizedPnlReport,
    pub valuation: ValuationState,
    pub warnings: Vec<TxWarning>,
}

/// Realized PnL for the transaction. `supported` is true only for self-closing
/// (atomic / flash-funded arbitrage) transactions; otherwise `reason` explains
/// why a deterministic figure is not computable from a single transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealizedPnlReport {
    pub supported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gross_usd: Option<DisplayMoney>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_usd: Option<DisplayMoney>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub entries: Vec<RealizedPnlEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealizedPnlEntry {
    pub beneficiary: String,
    pub asset_lane: String,
    pub asset_label: String,
    pub gross_amount: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryDeltaRow {
    pub subject: String,
    pub asset_lane: String,
    pub asset_label: String,
    /// "Inflow" or "Outflow".
    pub direction: String,
    pub quantity: String,
    pub signed_quantity: String,
    pub usd: DisplayMoney,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_confidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionEffectRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub effect: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotifRow {
    pub id: u32,
    pub kind: String,
    pub status: String,
    pub confidence: String,
    pub scope_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributionInfo {
    pub tx_signer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority_subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operating_subject: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineStats {
    pub economic_movements: usize,
    pub non_economic_movements: usize,
    pub frames: usize,
    pub logs: usize,
    pub tvfg_nodes: usize,
    pub tvfg_edges: usize,
    pub scopes: usize,
    pub primitives: usize,
}

/// Build the canonical single-transaction report from a completed analysis.
#[must_use]
pub fn tx_report(analysis: &TransactionAnalysis, chain_id: u64) -> TxReport {
    let summary = tx_economic_summary(analysis);
    let price_snapshot = analysis.price_snapshot.as_ref();
    let asset_display = asset_display_map(chain_id, &analysis.evidence);
    let intent = &analysis.intent_composition.projected_intent;
    let provenance = &analysis.intent_composition.provenance;
    let reverted = matches!(
        analysis.reconstruction.outcome,
        ExecutionOutcome::Reverted { .. }
    );
    let (token_in, token_out) = subject_token_flows(analysis);
    let hash = format!("{:#x}", analysis.evidence.tx.hash);

    let chain = ChainInfo {
        id: chain_id,
        name: chain_name(chain_id),
    };

    let tx = TxInfo {
        hash: hash.clone(),
        block_number: analysis.reconstruction.block_number,
        signer: addr(analysis.evidence.tx.from),
        to: analysis.evidence.tx.to.map(addr),
        etherscan_url: format!("https://etherscan.io/tx/{hash}"),
    };

    let gas = &analysis.reconstruction.gas;
    let execution = ExecutionInfo {
        outcome: if reverted { "Reverted" } else { "Success" }.to_string(),
        reverted,
        gas_used: gas.gas_used.to_string(),
        base_fee_per_gas: gas.base_fee.map(|fee| fee.to_string()),
        priority_fee_per_gas: gas.priority_fee_per_gas.to_string(),
        gas_cost_native: gas.total_cost().to_string(),
        gas_cost_usd: total_cost_quote_value(&analysis.economic, price_snapshot)
            .as_ref()
            .map(DisplayMoney::amount)
            .unwrap_or_else(|| DisplayMoney::unavailable("gas price unavailable")),
    };

    let classification = Classification {
        intent_kind: format!("{:?}", intent.kind),
        intent_label: intent_label(intent.kind).to_string(),
        status: format!("{:?}", intent.status),
        confidence: format!("{:?}", intent.confidence),
        actor: intent.actor.map(addr),
        actor_matches_signer: summary.intent_actor_matches_signer,
        matched_rule: provenance.matched_rule.clone(),
        rule_version: provenance.rule_version,
        structural_proof: provenance.structural_proof,
        fragments: analysis
            .intent_composition
            .fragments
            .iter()
            .map(|fragment| FragmentRow {
                kind: format!("{:?}", fragment.kind),
                status: format!("{:?}", fragment.status),
                confidence: format!("{:?}", fragment.confidence),
            })
            .collect(),
    };

    let economics = Economics {
        subject: summary.subject.map(addr),
        fee_usd: summary.fee_usd.clone(),
        inflow_usd: summary.inflow_usd.clone(),
        net_usd_before_gas: summary.net_usd_before_gas.clone(),
        net_usd_after_gas: summary.net_usd_after_gas.clone(),
        token_in,
        token_out,
        structural_profit_usd: summary.structural_profit_usd.clone(),
        realized_pnl: realized_pnl_report(analysis, price_snapshot, &asset_display),
        valuation: summary.valuation.clone(),
        warnings: summary.warnings.clone(),
    };

    let inventory_deltas = analysis
        .economic
        .inventory_deltas
        .iter()
        .map(|delta| {
            let display = asset_display.get(&delta.asset);
            let decimals = display.and_then(|d| d.decimals).or_else(|| {
                price_snapshot
                    .and_then(|snapshot| snapshot.price_for(delta.asset))
                    .map(|price| price.asset_decimals)
            });
            let usd = analysis
                .economic
                .priced_deltas
                .iter()
                .find(|priced| {
                    priced.inventory_delta.subject == delta.subject
                        && priced.inventory_delta.asset == delta.asset
                })
                .and_then(|priced| priced.quote_value.as_ref())
                .map(DisplayMoney::amount)
                .unwrap_or_else(|| DisplayMoney::unavailable("unpriced"));
            let (price_source, price_confidence) = price_snapshot
                .and_then(|snapshot| snapshot.price_for(delta.asset))
                .map(|price| {
                    (
                        Some(price.source_id.clone()),
                        Some(format!("{:?}", price.confidence)),
                    )
                })
                .unwrap_or((None, None));
            InventoryDeltaRow {
                subject: addr(delta.subject),
                asset_lane: lane_str(delta.asset),
                asset_label: asset_label_of(display, delta.asset),
                direction: format!("{:?}", delta.direction),
                quantity: format_asset_quantity(delta.quantity, decimals, 8),
                signed_quantity: delta.signed_quantity.to_string(),
                usd,
                price_source,
                price_confidence,
            }
        })
        .collect();

    let position_effects = analysis
        .economic
        .position_deltas
        .iter()
        .map(|delta| PositionEffectRow {
            subject: delta.subject.map(addr),
            effect: format!("{:?}", delta.effect),
            kind: format!("{:?}", delta.key.kind),
        })
        .collect();

    let motifs = analysis
        .l4
        .motifs
        .iter()
        .map(|motif| MotifRow {
            id: motif.id,
            kind: format!("{:?}", motif.kind),
            status: format!("{:?}", motif.status),
            confidence: format!("{:?}", motif.confidence),
            scope_id: motif.scope_id,
            actor: motif.actor.map(addr),
        })
        .collect();

    let attribution = AttributionInfo {
        tx_signer: addr(analysis.l3.attribution.tx_signer),
        authority_subject: analysis.l3.attribution.authority_subject.map(addr),
        operating_subject: analysis.l3.attribution.operating_subject.map(addr),
    };

    let pipeline_stats = PipelineStats {
        economic_movements: analysis.evidence.movements.economic.len(),
        non_economic_movements: analysis.evidence.movements.non_economic.len(),
        frames: analysis.evidence.frames.len(),
        logs: analysis.evidence.logs.len(),
        tvfg_nodes: analysis.tvfg.nodes.len(),
        tvfg_edges: analysis.tvfg.edges.len(),
        scopes: analysis.l3.scopes.scopes.len(),
        primitives: analysis.l3.primitives.len(),
    };

    TxReport {
        schema_version: TX_REPORT_SCHEMA_VERSION,
        chain,
        tx,
        execution,
        classification,
        economics,
        inventory_deltas,
        position_effects,
        motifs,
        attribution,
        pipeline_stats,
    }
}

fn realized_pnl_report(
    analysis: &TransactionAnalysis,
    price_snapshot: Option<&PriceSnapshot>,
    asset_display: &std::collections::BTreeMap<LaneId, AssetDisplay>,
) -> RealizedPnlReport {
    if analysis.economic.realized_pnl.is_empty() {
        return RealizedPnlReport {
            supported: false,
            basis: None,
            gross_usd: None,
            net_usd: None,
            reason: Some("requires_multi_transaction_state".to_string()),
            entries: Vec::new(),
        };
    }
    let gross = realized_pnl_total_gross_quote_value(&analysis.economic, price_snapshot);
    let net = realized_pnl_net_quote_value(&analysis.economic, price_snapshot);
    let basis = analysis
        .economic
        .realized_pnl
        .first()
        .map(|entry| format!("{:?}", entry.basis));
    let entries = analysis
        .economic
        .realized_pnl
        .iter()
        .map(|entry| {
            let display = asset_display.get(&entry.profit_asset);
            let decimals = display.and_then(|d| d.decimals).or_else(|| {
                price_snapshot
                    .and_then(|snapshot| snapshot.price_for(entry.profit_asset))
                    .map(|price| price.asset_decimals)
            });
            RealizedPnlEntry {
                beneficiary: addr(entry.beneficiary),
                asset_lane: lane_str(entry.profit_asset),
                asset_label: asset_label_of(display, entry.profit_asset),
                gross_amount: format_asset_quantity(entry.gross_amount, decimals, 8),
            }
        })
        .collect();
    RealizedPnlReport {
        supported: true,
        basis,
        gross_usd: Some(
            gross
                .as_ref()
                .map(DisplayMoney::amount)
                .unwrap_or_else(|| DisplayMoney::unavailable("unpriced profit asset")),
        ),
        net_usd: Some(
            net.as_ref()
                .map(DisplayMoney::amount)
                .unwrap_or_else(|| DisplayMoney::unavailable("unpriced profit asset")),
        ),
        reason: None,
        entries,
    }
}

fn asset_label_of(display: Option<&AssetDisplay>, asset: LaneId) -> String {
    display
        .map(|d| d.label.clone())
        .unwrap_or_else(|| lane_str(asset))
}

fn lane_str(asset: LaneId) -> String {
    format!("{asset:?}")
}

fn addr(address: Address) -> String {
    format!("{address:?}")
}

fn chain_name(chain_id: u64) -> String {
    match chain_id {
        1 => "ethereum",
        8453 => "base",
        42161 => "arbitrum",
        10 => "optimism",
        137 => "polygon",
        _ => return format!("chain-{chain_id}"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_version_is_set_and_serializes() {
        // A minimal smoke test that the report type round-trips through serde and
        // pins the schema version. Full-fidelity assertions live in the
        // end-to-end CLI verification (see the plan's verification section).
        let report = TxReport {
            schema_version: TX_REPORT_SCHEMA_VERSION,
            chain: ChainInfo {
                id: 1,
                name: chain_name(1),
            },
            tx: TxInfo {
                hash: "0x00".into(),
                block_number: 1,
                signer: "0x01".into(),
                to: None,
                etherscan_url: "https://etherscan.io/tx/0x00".into(),
            },
            execution: ExecutionInfo {
                outcome: "Success".into(),
                reverted: false,
                gas_used: "21000".into(),
                base_fee_per_gas: None,
                priority_fee_per_gas: "0".into(),
                gas_cost_native: "0".into(),
                gas_cost_usd: DisplayMoney::zero(),
            },
            classification: Classification {
                intent_kind: "Swap".into(),
                intent_label: "Swap".into(),
                status: "Proven".into(),
                confidence: "High".into(),
                actor: None,
                actor_matches_signer: true,
                matched_rule: None,
                rule_version: None,
                structural_proof: false,
                fragments: Vec::new(),
            },
            economics: Economics {
                subject: None,
                fee_usd: DisplayMoney::zero(),
                inflow_usd: DisplayMoney::zero(),
                net_usd_before_gas: DisplayMoney::zero(),
                net_usd_after_gas: DisplayMoney::zero(),
                token_in: String::new(),
                token_out: String::new(),
                structural_profit_usd: DisplayMoney::zero(),
                realized_pnl: RealizedPnlReport {
                    supported: false,
                    basis: None,
                    gross_usd: None,
                    net_usd: None,
                    reason: Some("requires_multi_transaction_state".into()),
                    entries: Vec::new(),
                },
                valuation: ValuationState {
                    snapshot_id: None,
                    priced_assets: 0,
                    total_assets: 0,
                    unpriced_assets: Vec::new(),
                    price_warning: None,
                    refusals: Vec::new(),
                },
                warnings: Vec::new(),
            },
            inventory_deltas: Vec::new(),
            position_effects: Vec::new(),
            motifs: Vec::new(),
            attribution: AttributionInfo {
                tx_signer: "0x01".into(),
                authority_subject: None,
                operating_subject: None,
            },
            pipeline_stats: PipelineStats {
                economic_movements: 0,
                non_economic_movements: 0,
                frames: 0,
                logs: 0,
                tvfg_nodes: 0,
                tvfg_edges: 0,
                scopes: 0,
                primitives: 0,
            },
        };
        let json = serde_json::to_string(&report).expect("serialize TxReport");
        assert!(json.contains("\"schema_version\":1"));
        let parsed: TxReport = serde_json::from_str(&json).expect("round-trip TxReport");
        assert_eq!(parsed.schema_version, TX_REPORT_SCHEMA_VERSION);
    }
}
