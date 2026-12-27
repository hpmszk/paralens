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

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{keccak256, Address, U256};
use paralens_verify::Sealed;
use serde::{Deserialize, Serialize};

use crate::analysis::TransactionAnalysis;
use crate::economic_valuation::{
    amount_quote_value, asset_display_map, format_asset_quantity, realized_pnl_net_quote_value,
    realized_pnl_total_gross_quote_value, total_cost_quote_value, AssetDisplay,
};
use crate::l2_ledger::tvfg::{Edge, EdgeId, LaneId};
use crate::l4_meaning::MotifStatus;
use crate::l6_economic::policy::PriceSnapshot;
use crate::presentation::economic::{
    subject_token_flows, tx_economic_summary, DisplayMoney, TxWarning, ValuationState,
};
use crate::presentation::labels::{intent_label, motif_label, protocol_label};
use crate::reconstruction::ExecutionOutcome;
use crate::registry::{
    flagged_label, infra_label, EventSemantic, RegistryResolver, RegistryResolverImpl,
};

/// Current `TxReport` schema version. Bump on any breaking field change.
///
/// v2: added `steps` — the ordered execution timeline (one entry per L4 motif).
pub const TX_REPORT_SCHEMA_VERSION: u32 = 2;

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
    /// Ordered, human-readable timeline of what happened, step by step. Each
    /// step is one L4 motif (the semantic unit), sorted by execution order.
    /// Subordinated mechanism steps (e.g. a wrap that only enables a swap) carry
    /// `mechanism: true` so the UI can collapse them by default.
    pub steps: Vec<ExecutionStepRow>,
    // ── drill-down ──
    pub inventory_deltas: Vec<InventoryDeltaRow>,
    pub position_effects: Vec<PositionEffectRow>,
    pub motifs: Vec<MotifRow>,
    pub attribution: AttributionInfo,
    pub pipeline_stats: PipelineStats,
    /// Typed Morpho Blue actions (market id, action, parties, raw amounts)
    /// decoded from this transaction's logs. Empty for non-Morpho transactions;
    /// omitted from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub morpho_actions: Vec<crate::morpho::MorphoActionRef>,
    /// What this report was computed from, and the hash that binds it to
    /// that. `None` only for reports produced before sealing existed (for
    /// example, entries in an old `TX_REPORT_CACHE_DIR`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<TxSeal>,
}

/// The pins of a [`TxReport`] and its content hash.
///
/// L1–L6 are pure functions of the L0 inputs, so a report is fully determined
/// by `(inputs, engine, registry, prices)`. Anyone holding the same inputs and
/// the same engine build can re-derive the report and must arrive at
/// `output_hash`; `TxReport::verify_hash` checks a report against its own hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxSeal {
    /// Content id of `(tx, trace)` exactly as the provider served them.
    pub input_id: String,
    /// `paralens-core` version that produced the report.
    pub engine: String,
    /// Content id of the protocol registry snapshot used for attribution.
    pub registry_snapshot: String,
    /// Content id of the pinned prices, when the report was valued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_snapshot: Option<String>,
    /// Content id of the whole report with this field left out.
    pub output_hash: String,
}

/// The bytes a [`TxReport`] seal covers: the full report, minus
/// `seal.output_hash`. Covering every field rather than a hand-picked view
/// means a field added later cannot escape the hash.
pub struct TxReportHashView<'a>(&'a TxReport);

impl Serialize for TxReportHashView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serde_json::to_value(self.0).map_err(serde::ser::Error::custom)?;
        if let Some(seal) = value
            .get_mut("seal")
            .and_then(serde_json::Value::as_object_mut)
        {
            seal.remove("output_hash");
        }
        value.serialize(serializer)
    }
}

impl Sealed for TxReport {
    type HashView<'a> = TxReportHashView<'a>;

    fn hash_view(&self) -> TxReportHashView<'_> {
        TxReportHashView(self)
    }

    /// Empty for an unsealed report, which therefore never verifies.
    fn output_hash(&self) -> &str {
        self.seal
            .as_ref()
            .map_or("", |seal| seal.output_hash.as_str())
    }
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

/// A counterparty cited by a step — a clean address plus an optional public
/// label (e.g. a known builder or flagged exploiter) for premium attribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepCounterparty {
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One asset moved within a single execution step, with its priced value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepAssetFlow {
    pub asset_lane: String,
    pub asset_label: String,
    /// Human-formatted token quantity (decimals applied where known).
    pub quantity: String,
    pub usd: DisplayMoney,
}

/// One step in the execution timeline — a single semantic action, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionStepRow {
    /// 1-based position in the ordered timeline.
    pub index: u32,
    /// Raw motif enum name, e.g. "ProtocolSwap".
    pub kind: String,
    /// Customer-facing label, e.g. "Swap".
    pub label: String,
    /// One-line plain-English description of the step. A swap reads sold → bought
    /// from the trader's side, even when `actor` is the pool.
    pub narrative: String,
    pub status: String,
    pub confidence: String,
    /// `true` when this step is a subordinated mechanism (e.g. a wrap/unwrap that
    /// only exists to enable an enclosing action). The UI collapses these.
    pub mechanism: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Resolved protocol/venue name (e.g. "Uniswap v3") when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Assets entering the actor in this step.
    pub inputs: Vec<StepAssetFlow>,
    /// Assets leaving the actor in this step.
    pub outputs: Vec<StepAssetFlow>,
    /// Counterparties (pools, protocols), with public labels when known.
    pub counterparties: Vec<StepCounterparty>,
    /// The dominant USD magnitude of the step (largest priced leg).
    pub value_usd: DisplayMoney,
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
///
/// `registry` is used to resolve protocol/venue names for the execution
/// timeline; pass the same resolver that drove the analysis.
#[must_use]
pub fn tx_report(
    analysis: &TransactionAnalysis,
    chain_id: u64,
    registry: &RegistryResolverImpl,
) -> TxReport {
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

    let steps = execution_steps(analysis, registry, &asset_display, price_snapshot);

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

    let mut report = TxReport {
        schema_version: TX_REPORT_SCHEMA_VERSION,
        chain,
        tx,
        execution,
        classification,
        economics,
        steps,
        inventory_deltas,
        position_effects,
        motifs,
        attribution,
        pipeline_stats,
        morpho_actions: analysis.morpho_actions.clone(),
        seal: Some(TxSeal {
            input_id: analysis.reconstruction.input_id.clone(),
            engine: env!("CARGO_PKG_VERSION").to_string(),
            registry_snapshot: registry.snapshot().id.clone(),
            price_snapshot: price_snapshot.map(|prices| prices.snapshot_id.clone()),
            output_hash: String::new(),
        }),
    };
    let output_hash = report
        .recompute_hash()
        .expect("a TxReport is plain data and always canonicalizes");
    if let Some(seal) = report.seal.as_mut() {
        seal.output_hash = output_hash;
    }
    report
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

/// Build the ordered execution timeline: one step per L4 motif, sorted by the
/// earliest edge execution index. Refused motifs are dropped; mechanism motifs
/// are flagged (not dropped) so the UI can collapse them by default.
fn execution_steps(
    analysis: &TransactionAnalysis,
    registry: &RegistryResolverImpl,
    asset_display: &BTreeMap<LaneId, AssetDisplay>,
    price_snapshot: Option<&PriceSnapshot>,
) -> Vec<ExecutionStepRow> {
    let edge_by_id: BTreeMap<EdgeId, &Edge> = analysis
        .tvfg
        .edges
        .iter()
        .map(|edge| (edge.id, edge))
        .collect();

    let venues = swap_venues(analysis, registry);

    // (min execution index, motif id, row) — sorted to produce the timeline.
    let mut ordered: Vec<(u32, u32, ExecutionStepRow)> = Vec::new();

    for motif in &analysis.l4.motifs {
        if motif.status == MotifStatus::Refused {
            continue;
        }

        let min_exec = motif
            .input_edges
            .iter()
            .chain(&motif.output_edges)
            .chain(&motif.fee_edges)
            .filter_map(|edge_id| edge_by_id.get(edge_id))
            .map(|edge| edge.provenance.execution_index)
            .min()
            .unwrap_or(u32::MAX);

        let inputs = aggregate_flows(
            &motif.input_edges,
            &edge_by_id,
            asset_display,
            price_snapshot,
        );
        let outputs = aggregate_flows(
            &motif.output_edges,
            &edge_by_id,
            asset_display,
            price_snapshot,
        );

        let protocol = motif
            .registry_evidence
            .iter()
            .find_map(|evidence| registry.protocol(evidence))
            .map(|id| protocol_label(&id));

        let counterparties = motif
            .counterparties
            .iter()
            .map(|cp| counterparty_of(*cp))
            .collect::<Vec<_>>();

        let value_usd = dominant_usd(&inputs, &outputs);
        let label = motif_label(motif.kind);
        // A swap whose actor is the pool itself is told from the trader's side:
        // what the pool received is what the trader sold.
        let actor_is_venue = motif.actor.is_some_and(|actor| venues.contains(&actor));
        let narrative = if actor_is_venue && !inputs.is_empty() && !outputs.is_empty() {
            step_narrative(label, &outputs, &inputs, protocol.as_deref())
        } else {
            step_narrative(label, &inputs, &outputs, protocol.as_deref())
        };

        ordered.push((
            min_exec,
            motif.id,
            ExecutionStepRow {
                index: 0,
                kind: format!("{:?}", motif.kind),
                label: label.to_string(),
                narrative,
                status: format!("{:?}", motif.status),
                confidence: format!("{:?}", motif.confidence),
                mechanism: motif.mechanism,
                actor: motif.actor.map(addr),
                protocol,
                inputs,
                outputs,
                counterparties,
                value_usd,
            },
        ));
    }

    ordered.sort_by_key(|(exec, id, _)| (*exec, *id));
    ordered
        .into_iter()
        .enumerate()
        .map(|(i, (_, _, mut row))| {
            row.index = (i as u32) + 1;
            row
        })
        .collect()
}

/// `Swap` events that only a pool emits: Uniswap v2, v3 and v4 and their forks,
/// and PancakeSwap v3.
const POOL_SWAP_EVENTS: [&str; 4] = [
    "Swap(address,uint256,uint256,uint256,uint256,address)",
    "Swap(address,address,int256,int256,uint160,uint128,int24)",
    "Swap(bytes32,address,int128,int128,uint160,uint128,int24,uint24)",
    "Swap(address,address,int256,int256,uint160,uint128,int24,uint128,uint128)",
];

/// Contracts that acted as a pool in this transaction: they emitted a pool's
/// `Swap` event, or one the registry knows as a swap.
fn swap_venues(
    analysis: &TransactionAnalysis,
    registry: &RegistryResolverImpl,
) -> BTreeSet<Address> {
    let pool_events = POOL_SWAP_EVENTS.map(keccak256);
    let events = &analysis.l4.annotations.events;
    analysis
        .evidence
        .logs
        .iter()
        .filter(|log| {
            log.topics.first().is_some_and(|t| pool_events.contains(t))
                || events.get(&log.log_index).is_some_and(|refs| {
                    refs.iter()
                        .any(|e| registry.event_semantic(e) == Some(EventSemantic::Swap))
                })
        })
        .map(|log| log.address)
        .collect()
}

/// Sum a set of edges by asset and price each total in its own right.
fn aggregate_flows(
    edge_ids: &[EdgeId],
    edge_by_id: &BTreeMap<EdgeId, &Edge>,
    asset_display: &BTreeMap<LaneId, AssetDisplay>,
    price_snapshot: Option<&PriceSnapshot>,
) -> Vec<StepAssetFlow> {
    let mut by_asset: BTreeMap<LaneId, U256> = BTreeMap::new();
    for edge_id in edge_ids {
        if let Some(edge) = edge_by_id.get(edge_id) {
            let entry = by_asset.entry(edge.asset).or_default();
            *entry = entry.saturating_add(edge.amount);
        }
    }
    by_asset
        .into_iter()
        .map(|(asset, amount)| {
            let display = asset_display.get(&asset);
            let decimals = display.and_then(|d| d.decimals).or_else(|| {
                price_snapshot
                    .and_then(|snapshot| snapshot.price_for(asset))
                    .map(|price| price.asset_decimals)
            });
            let usd = amount_quote_value(asset, amount, price_snapshot)
                .as_ref()
                .map(DisplayMoney::amount)
                .unwrap_or_else(|| DisplayMoney::unavailable("unpriced"));
            StepAssetFlow {
                asset_lane: lane_str(asset),
                asset_label: asset_label_of(display, asset),
                quantity: format_asset_quantity(amount, decimals, 8),
                usd,
            }
        })
        .collect()
}

/// The dominant USD magnitude of a step: the largest priced leg. Used as the
/// step's headline value. Falls back to unavailable when nothing is priced.
fn dominant_usd(inputs: &[StepAssetFlow], outputs: &[StepAssetFlow]) -> DisplayMoney {
    inputs
        .iter()
        .chain(outputs)
        .filter(|flow| flow.usd.available)
        .max_by(|a, b| {
            usd_magnitude(&a.usd)
                .partial_cmp(&usd_magnitude(&b.usd))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|flow| flow.usd.clone())
        .unwrap_or_else(|| DisplayMoney::unavailable("unpriced"))
}

/// Parse a `DisplayMoney` back to an absolute numeric magnitude for comparison
/// only (not for display). Tolerant of "$" prefix and thousands separators.
fn usd_magnitude(money: &DisplayMoney) -> f64 {
    money
        .text
        .trim_start_matches('$')
        .replace(',', "")
        .parse::<f64>()
        .map(f64::abs)
        .unwrap_or(0.0)
}

/// One-line plain-English description of a step from its priced flows.
fn step_narrative(
    label: &str,
    inputs: &[StepAssetFlow],
    outputs: &[StepAssetFlow],
    protocol: Option<&str>,
) -> String {
    let join_assets = |flows: &[StepAssetFlow]| -> String {
        flows
            .iter()
            .map(|flow| format!("{} {}", flow.quantity, flow.asset_label))
            .collect::<Vec<_>>()
            .join(" + ")
    };
    // `output_edges` are what the actor gave; `input_edges` are what it received.
    let given = join_assets(outputs);
    let received = join_assets(inputs);
    let venue = protocol.map(|p| format!(" on {p}")).unwrap_or_default();

    match (given.is_empty(), received.is_empty()) {
        (false, false) => format!("{label}: {given} → {received}{venue}"),
        (false, true) => format!("{label}: {given}{venue}"),
        (true, false) => format!("{label}: received {received}{venue}"),
        (true, true) => match protocol {
            Some(p) => format!("{label} on {p}"),
            None => label.to_string(),
        },
    }
}

/// Resolve a counterparty address into a clean address plus an optional public
/// label (flagged exploiter / known infrastructure) when one is curated.
fn counterparty_of(address: Address) -> StepCounterparty {
    let formatted = addr(address);
    let label = flagged_label(&formatted)
        .map(|tag| tag.label.to_string())
        .or_else(|| infra_label(&formatted).map(|tag| tag.label.to_string()));
    StepCounterparty {
        address: formatted,
        label,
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

    fn flow(label: &str, qty: &str, usd: &str) -> StepAssetFlow {
        StepAssetFlow {
            asset_lane: "0x".into(),
            asset_label: label.into(),
            quantity: qty.into(),
            usd: DisplayMoney {
                text: usd.into(),
                available: true,
                reason: None,
            },
        }
    }

    #[test]
    fn narrative_reads_gave_to_got_for_a_swap() {
        let given = vec![flow("USDC", "1,000", "$1,000")];
        let received = vec![flow("WETH", "0.25", "$1,002")];
        let s = step_narrative("Swap", &received, &given, Some("Uniswap v3"));
        // inputs = received (got), outputs = given (gave)
        assert_eq!(s, "Swap: 1,000 USDC → 0.25 WETH on Uniswap v3");
    }

    #[test]
    fn pool_swap_event_hashes_are_the_ones_on_chain() {
        let hashes = POOL_SWAP_EVENTS.map(|e| format!("{:x}", keccak256(e)));
        let known = ["d78ad95f", "c42079f9", "40e9cecb", "19b47279"];
        for (hash, prefix) in hashes.iter().zip(known) {
            assert!(hash.starts_with(prefix), "{hash} is not {prefix}…");
        }
    }

    #[test]
    fn narrative_handles_transfer_and_receive_and_bare() {
        let one_eth = vec![flow("ETH", "1", "$3,000")];
        assert_eq!(
            step_narrative("Transfer", &[], &one_eth, None),
            "Transfer: 1 ETH"
        );
        assert_eq!(
            step_narrative("Transfer", &one_eth, &[], None),
            "Transfer: received 1 ETH"
        );
        assert_eq!(
            step_narrative("Approval granted", &[], &[], Some("Permit2")),
            "Approval granted on Permit2"
        );
        assert_eq!(step_narrative("Reverted", &[], &[], None), "Reverted");
    }

    #[test]
    fn dominant_usd_picks_the_largest_priced_leg() {
        let inputs = vec![flow("WETH", "0.25", "$1,002.50")];
        let outputs = vec![flow("USDC", "1,000", "$1,000")];
        assert_eq!(dominant_usd(&inputs, &outputs).text, "$1,002.50");
    }

    #[test]
    fn dominant_usd_is_unavailable_when_nothing_priced() {
        let unpriced = vec![StepAssetFlow {
            asset_lane: "0x".into(),
            asset_label: "X".into(),
            quantity: "1".into(),
            usd: DisplayMoney::unavailable("unpriced"),
        }];
        assert!(!dominant_usd(&unpriced, &[]).available);
    }

    #[test]
    fn usd_magnitude_parses_prefixed_and_grouped() {
        assert!((usd_magnitude(&flow("X", "1", "$1,234.56").usd) - 1234.56).abs() < 1e-6);
        assert_eq!(usd_magnitude(&DisplayMoney::unavailable("x")), 0.0);
    }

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
            steps: Vec::new(),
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
            morpho_actions: Vec::new(),
            seal: None,
        };
        let json = serde_json::to_string(&report).expect("serialize TxReport");
        assert!(json.contains("\"schema_version\":2"));
        let parsed: TxReport = serde_json::from_str(&json).expect("round-trip TxReport");
        assert_eq!(parsed.schema_version, TX_REPORT_SCHEMA_VERSION);

        // An unsealed report (e.g. an old cache entry) never verifies.
        assert_eq!(report.verify_hash(), Ok(false));
        assert!(
            !json.contains("\"seal\""),
            "unsealed reports omit the field"
        );

        // Sealed: verifies, survives a JSON round trip, and any edit breaks it.
        let mut sealed = report;
        sealed.seal = Some(TxSeal {
            input_id: "blake3:in".into(),
            engine: "0.0.0".into(),
            registry_snapshot: "blake3:reg".into(),
            price_snapshot: None,
            output_hash: String::new(),
        });
        let hash = sealed.recompute_hash().expect("hash");
        sealed.seal.as_mut().expect("seal").output_hash = hash;
        assert_eq!(sealed.verify_hash(), Ok(true));
        let reread: TxReport =
            serde_json::from_str(&serde_json::to_string(&sealed).expect("serialize"))
                .expect("parse");
        assert_eq!(reread.verify_hash(), Ok(true));

        let mut tampered = sealed.clone();
        tampered.classification.intent_kind = "Liquidation".into();
        assert_eq!(tampered.verify_hash(), Ok(false));
        let mut repinned = sealed;
        repinned.seal.as_mut().expect("seal").input_id = "blake3:other".into();
        assert_eq!(
            repinned.verify_hash(),
            Ok(false),
            "pins are inside the hash"
        );
    }
}
