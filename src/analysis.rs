//! Shared transaction analysis pipeline.
//!
//! This module is the crate-level orchestration boundary for L0 through L6.
//! Binaries should use it for analysis and keep CLI, RPC wiring, and display
//! logic outside the layer pipeline.

use alloy_primitives::B256;

use crate::economic_valuation::{build_usd_price_snapshot, usd_quote_lane_id};
use crate::l1_evidence::{BalanceDiff, Evidence, EvidenceTx};
use crate::reconstruction::movements::v4 as v4_movements;
use crate::l2_ledger::tvfg::TVFG;
use crate::l2_ledger::{asset_lane_id, build_tvfg, collapse_relay_nodes};
use crate::l3_structure::{build_l3_structure, L3Structure};
use crate::l4_meaning::{build_l4_meaning_from_evidence, L4BuildOptions, L4Meaning};
use crate::l5_composition::{compose_intent_composition, Intent, IntentComposition};
use crate::l6_economic::{
    EconomicCost, EconomicCostKind, EconomicOutcomeBuilder, EconomicPolicy, PricePolicy,
    PriceSnapshot, TransactionEconomicOutcome,
};
use crate::reconstruction::attribution::AttributedTransaction;
use crate::reconstruction::{
    process_transaction_full, AssetId, ChainId, ChainProvider, ExecutionOutcome, GasAccounting,
    ReconstructionOutput,
};
use crate::registry::RegistryResolverImpl;

#[derive(Debug, Clone)]
pub struct AnalyzeOptions<'a> {
    pub chain_id: ChainId,
    pub registry: &'a RegistryResolverImpl,
    pub classifier_version: u32,
    pub price_rpc_url: Option<&'a str>,
    /// Pre-fetched balance diff from `prestateTracer`.
    /// When `Some`, attached to Evidence for ground-truth validation.
    pub balance_diff: Option<BalanceDiff>,
}

#[derive(Debug, Clone)]
pub struct TransactionAnalysis {
    pub reconstruction: ReconstructionOutput,
    pub attribution: AttributedTransaction,
    pub evidence: Evidence,
    pub tvfg: TVFG,
    pub l3: L3Structure,
    pub l4: L4Meaning,
    pub intent_composition: IntentComposition,
    pub intents: Vec<Intent>,
    pub price_snapshot: Option<PriceSnapshot>,
    pub price_warning: Option<String>,
    pub economic: TransactionEconomicOutcome,
}

pub async fn analyze_transaction<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
    options: AnalyzeOptions<'_>,
) -> anyhow::Result<TransactionAnalysis> {
    let (mut reconstruction, attribution) = process_transaction_full(provider, tx_hash).await?;
    let tx_reverted = matches!(reconstruction.outcome, ExecutionOutcome::Reverted { .. });
    let chain_id = options.chain_id.as_u64();

    // V4 Swap event → synthetic economic movements
    if !tx_reverted && !reconstruction.v4_currencies.is_empty() {
        let v4_events = v4_movements::decode_v4_swap_events(&attribution.attributed_logs);
        if !v4_events.is_empty() {
            let base_idx = reconstruction
                .movements
                .economic
                .iter()
                .map(|m| m.execution_index)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            let synthetic = v4_movements::synthesize_v4_movements(
                &v4_events,
                &reconstruction.v4_currencies,
                &tx_hash,
                base_idx,
            );
            if !synthetic.is_empty() {
                tracing::debug!(
                    count = synthetic.len(),
                    "V4: synthesized {} economic movements from Swap events",
                    synthetic.len()
                );
                reconstruction.movements.economic.extend(synthetic);
            }
        }
    }

    let mut evidence = Evidence::from_parts(
        EvidenceTx {
            hash: tx_hash,
            from: attribution
                .frames
                .first()
                .map(|frame| frame.from)
                .unwrap_or_default(),
            to: attribution.frames.first().and_then(|frame| frame.to),
            chain_id,
            block_number: reconstruction.block_number,
        },
        reconstruction.movements.clone(),
        &attribution,
    );
    evidence.balance_diff = options.balance_diff.clone();

    let mut tvfg = build_tvfg(&evidence)?;
    collapse_relay_nodes(&mut tvfg, evidence.tx.from, evidence.tx.to);
    let l3 = build_l3_structure(&evidence, &tvfg);
    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        options.registry,
        &L4BuildOptions {
            registry_snapshot_id: options.registry.snapshot().id.clone(),
            tx_reverted,
        },
    );
    let intent_composition = compose_intent_composition(
        &l4,
        &l3.attribution,
        &evidence,
        options.classifier_version,
    );
    let intents = vec![intent_composition.projected_intent.clone()];

    let (price_snapshot, price_warning) = match options.price_rpc_url {
        Some(rpc_url) => match build_usd_price_snapshot(
            rpc_url,
            chain_id,
            reconstruction.block_number,
            &evidence,
        )
        .await
        {
            Ok(snapshot) => (Some(snapshot), None),
            Err(error) => (None, Some(error.to_string())),
        },
        None => (None, None),
    };

    let economic_policy = price_snapshot
        .as_ref()
        .map(|snapshot| EconomicPolicy {
            price_policy: PricePolicy::PinnedSnapshot {
                snapshot_id: snapshot.snapshot_id.clone(),
                quote_asset: usd_quote_lane_id(),
            },
            ..EconomicPolicy::default()
        })
        .unwrap_or_default();
    let mut economic_builder =
        EconomicOutcomeBuilder::new(economic_policy).with_costs(gas_costs(
            chain_id,
            &evidence,
            &reconstruction.gas,
        ));
    if let Some(snapshot) = price_snapshot.clone() {
        economic_builder = economic_builder.with_price_snapshot(snapshot);
    }
    let economic = economic_builder.build(&tvfg, &l3, &l4, &intents);

    Ok(TransactionAnalysis {
        reconstruction,
        attribution,
        evidence,
        tvfg,
        l3,
        l4,
        intent_composition,
        intents,
        price_snapshot,
        price_warning,
        economic,
    })
}

fn gas_costs(chain_id: u64, evidence: &Evidence, gas: &GasAccounting) -> Vec<EconomicCost> {
    let total_cost = gas.total_cost();
    if total_cost.is_zero() {
        return Vec::new();
    }
    vec![EconomicCost {
        payer: Some(evidence.tx.from),
        asset: asset_lane_id(chain_id, &AssetId::NativeEth),
        amount: total_cost,
        kind: EconomicCostKind::Gas,
    }]
}
