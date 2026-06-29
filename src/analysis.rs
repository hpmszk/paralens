//! Shared transaction analysis pipeline.
//!
//! This module is the crate-level orchestration boundary for L0 through L6.
//! Binaries should use it for analysis and keep CLI, RPC wiring, and display
//! logic outside the layer pipeline.

use alloy_primitives::{Address, B256};

use crate::economic_valuation::{build_usd_price_snapshot, usd_quote_lane_id};
use crate::l1_evidence::{BalanceDiff, Evidence, EvidenceTx};
use crate::l2_ledger::tvfg::TVFG;
use crate::l2_ledger::{asset_lane_id, build_tvfg, collapse_relay_nodes};
use crate::l3_structure::{build_l3_structure_with_registry, L3Structure};
use crate::l4_meaning::{build_l4_meaning_from_evidence, L4BuildOptions, L4Meaning};
use crate::l5_composition::{compose_intent_composition, Intent, IntentComposition};
use crate::l6_economic::{
    EconomicCost, EconomicCostKind, EconomicOutcomeBuilder, EconomicPolicy, GasAttribution,
    PricePolicy, PriceSnapshot, TransactionEconomicOutcome,
};
use crate::reconstruction::attribution::{AttributedTransaction, CallType};
use crate::reconstruction::movements::v4 as v4_movements;
use crate::reconstruction::movements::{NonEconomicMovement, NonEconomicReason};
use crate::reconstruction::{
    process_transaction_full, AssetId, ChainId, ChainProvider, ExecutionOutcome, GasAccounting,
    ReconstructionOutput,
};
use crate::registry::flagged::{flagged_label, FlaggedTag};
use crate::registry::{RegistryResolver, RegistryResolverImpl};

#[derive(Clone)]
pub struct AnalyzeOptions<'a> {
    pub chain_id: ChainId,
    pub registry: &'a RegistryResolverImpl,
    pub classifier_version: u32,
    pub price_rpc_url: Option<&'a str>,
    /// Pre-fetched balance diff from `prestateTracer`.
    /// When `Some`, attached to Evidence for ground-truth validation.
    pub balance_diff: Option<BalanceDiff>,
    /// Optional hook for live progress (e.g. `fetch_wallet --verbose`).
    #[allow(dead_code)]
    pub on_stage: Option<&'a (dyn Fn(&'static str) + Send + Sync)>,
}

impl<'a> AnalyzeOptions<'a> {
    fn stage(&self, label: &'static str) {
        if let Some(cb) = self.on_stage {
            cb(label);
        }
    }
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
    /// Per-transaction non-value behavioral / exploit signals (deployments, method
    /// selector, venues touched, flagged actor/counterparty). Single-transaction
    /// groundwork for wallet profiling / auto exploit detection.
    pub behavioral: BehavioralSignals,
}

/// Non-value, behavioral signals extracted from a single transaction — the kind of
/// attributes (contract deployments, method calls, multi-venue activity, flagged
/// counterparties) that characterise attacker/MEV behavior and feed exploit scoring
/// without needing a cross-transaction wallet engine.
#[derive(Debug, Clone, Default)]
pub struct BehavioralSignals {
    /// Public attribution for the resolved actor / signer, if flagged (e.g. a known
    /// exploiter/drainer).
    pub flagged_actor: Option<FlaggedTag>,
    /// Public attribution for `tx.to`, if flagged.
    pub flagged_counterparty: Option<FlaggedTag>,
    /// The transaction's top-level 4-byte function selector.
    pub top_level_selector: Option<[u8; 4]>,
    /// Contracts deployed by this transaction (CREATE/CREATE2 frames).
    pub contracts_created: Vec<Address>,
    /// Distinct contract addresses the signer's call reached (a proxy for the number
    /// of venues/pools touched).
    pub distinct_venues_touched: usize,
    /// The signer's net position is receive-only (no real outflow lane).
    pub received_only: bool,
}

pub async fn analyze_transaction<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
    options: AnalyzeOptions<'_>,
) -> anyhow::Result<TransactionAnalysis> {
    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H1",
            "analysis.rs:analyze_transaction",
            "stage start: process_transaction_full",
            serde_json::json!({ "tx": format!("{tx_hash:#x}") }),
        );
    }
    // #endregion
    options.stage("L0 fetch transaction, trace, reconstruct");
    let (mut reconstruction, attribution) = process_transaction_full(provider, tx_hash).await?;
    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H1",
            "analysis.rs:analyze_transaction",
            "stage done: process_transaction_full",
            serde_json::json!({
                "frames": attribution.frames.len(),
                "economic_movements": reconstruction.movements.economic.len(),
            }),
        );
    }
    // #endregion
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

                // Suppress settlement Transfers that duplicate V4 synthetics.
                // V4 PoolManager settles via WETH ERC-20 Transfers, but we've
                // already synthesized movements from Swap events on the same
                // WETH lane. Move duplicates to non_economic.
                let pm = v4_movements::V4_POOL_MANAGER;
                let weth_asset = AssetId::Erc20(v4_movements::CANONICAL_WETH_MAINNET);
                let mut dupes = Vec::new();
                let mut kept = Vec::new();
                for m in reconstruction.movements.economic.drain(..) {
                    let is_settlement = m.asset == weth_asset
                        && (m.from == pm || m.to == pm)
                        && synthetic.iter().any(|s| {
                            s.asset == m.asset
                                && ((s.from == m.from && s.to == m.to)
                                    || (s.from == m.to && s.to == m.from))
                        });
                    if is_settlement {
                        dupes.push(m);
                    } else {
                        kept.push(m);
                    }
                }
                reconstruction.movements.economic = kept;
                if !dupes.is_empty() {
                    tracing::debug!(
                        count = dupes.len(),
                        "V4: suppressed {} settlement Transfers as duplicates of synthetics",
                        dupes.len()
                    );
                    for m in dupes {
                        reconstruction
                            .movements
                            .non_economic
                            .push(NonEconomicMovement {
                                movement: m,
                                reason: NonEconomicReason::V4SettlementDuplicate,
                            });
                    }
                }

                reconstruction.movements.economic.extend(synthetic);
            }
        }
    }

    options.stage("L1 build evidence");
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

    options.stage("L2 build TVFG");
    let mut tvfg = build_tvfg(&evidence)?;
    // A `tx.to` that is registered infrastructure (a public router/aggregator) is
    // a transparent relay, not an operator, so allow it to be collapsed — this is
    // what lets a Uniswap V2 router sell's pool exchange leg close.
    let protect_tx_to = !evidence.tx.to.is_some_and(|to| {
        options
            .registry
            .resolve_contract(chain_id, to, evidence.tx.block_number)
            .iter()
            .find_map(|evidence_ref| options.registry.contract_role(evidence_ref))
            .as_ref()
            .is_some_and(crate::registry::is_infrastructure_role)
    });
    collapse_relay_nodes(&mut tvfg, evidence.tx.from, evidence.tx.to, protect_tx_to);
    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H4",
            "analysis.rs:analyze_transaction",
            "stage start: build_l3_structure",
            serde_json::json!({ "tvfg_edges": tvfg.edges.len() }),
        );
    }
    // #endregion
    options.stage("L3 structure + primitives");
    let l3 = build_l3_structure_with_registry(&evidence, &tvfg, options.registry);
    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H4",
            "analysis.rs:analyze_transaction",
            "stage done: build_l3_structure",
            serde_json::json!({ "primitives": l3.primitives.len() }),
        );
    }
    // #endregion
    options.stage("L4 meaning + motifs");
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
    options.stage("L5 intent composition");
    // Whole-transaction net inventory deltas of the operating contract (an MEV
    // bot / private settlement contract), if one was elected. L5 uses this to
    // recognise profit-only outcomes (gain with no net outflow) as arbitrage.
    let operating_subject_deltas = l3
        .attribution
        .operating_subject
        .and_then(|address| tvfg.by_address.get(&address))
        .and_then(|node_id| tvfg.nodes.get(node_id))
        .map(|node| node.delta.clone());
    // How many logs decode to a registry `Swap` event. Used as a fallback
    // "trading happened" signal for a profit-only operating contract when L3
    // could not assemble the swap legs into an exchange motif (e.g. Bancor
    // native-ETH flash arbs whose cycle stays in a Residual scope), and to tell a
    // single-hop routed swap (count == 1) apart from a multi-hop one (count >= 2)
    // when the legs shattered (e.g. a swap whose output went to an external
    // recipient). `has_registry_swap_event` is derived from the count.
    let registry_swap_event_count = evidence
        .logs
        .iter()
        .filter(|log| {
            options
                .registry
                .resolve_event(chain_id, log, reconstruction.block_number)
                .iter()
                .any(|reference| {
                    options.registry.event_semantic(reference)
                        == Some(crate::registry::EventSemantic::Swap)
                })
        })
        .count();
    let has_registry_swap_event = registry_swap_event_count > 0;
    // Whole-transaction net inventory deltas of the authority / signer. L5 uses
    // this for conduit-routed transactions to tell a signer's genuine arbitrage
    // (profit-only) apart from a directional swap whose routing artifact L3 can
    // mis-read as a closed cycle.
    let authority_address = l3
        .attribution
        .authority_subject
        .unwrap_or(l3.attribution.tx_signer);
    let authority_deltas = tvfg
        .by_address
        .get(&authority_address)
        .and_then(|node_id| tvfg.nodes.get(node_id))
        .map(|node| node.delta.clone());
    // Whether the authority received an NFT (ERC-721/1155) — the actor acquired an
    // NFT against a payment. Lets L5 recognise an NFT purchase/mint that L3/L4 only
    // resolved as transfers or a generic exchange.
    let authority_acquired_nft = tvfg.by_address.get(&authority_address).is_some_and(|node| {
        tvfg.edges.iter().any(|edge| {
            edge.to == *node
                && matches!(
                    edge.asset_kind,
                    crate::l2_ledger::tvfg::AssetKind::Erc721
                        | crate::l2_ledger::tvfg::AssetKind::Erc1155
                )
        })
    });
    // --- Per-transaction behavioral / exploit signals (non-value) ---
    // Contracts deployed by this tx (CREATE/CREATE2 frames), even when tx.to is set.
    let contracts_created: Vec<Address> = attribution
        .frames
        .iter()
        .filter(|frame| matches!(frame.call_type, CallType::Create | CallType::Create2))
        .filter_map(|frame| frame.to)
        .collect();
    let deployed_contract_count = contracts_created.len();
    // Top-level method selector (first 4 bytes of the tx input).
    let top_level_selector = attribution
        .frames
        .iter()
        .find(|frame| frame.call_type == CallType::TopLevel)
        .and_then(|frame| frame.sighash);
    // Distinct contracts the signer's call reached (CALL frames) — a proxy for the
    // number of venues/pools touched.
    let distinct_venues_touched = attribution
        .frames
        .iter()
        .filter(|frame| frame.call_type == CallType::Call)
        .filter_map(|frame| frame.to)
        .filter(|to| *to != authority_address)
        .collect::<std::collections::BTreeSet<Address>>()
        .len();
    // The signer's net is receive-only (received value, no real outflow lane) — the
    // signature of a dust probe/seed/harvest, not a trade.
    let received_only = authority_deltas.as_ref().is_some_and(|deltas| {
        deltas.values().any(|v| v.is_positive()) && !deltas.values().any(|v| v.is_negative())
    });
    // Multi-venue, receive-only contract call with no real value outcome (gated tight;
    // the L5 rule only fires as a bottom fallback).
    let dust_multipool_interaction =
        evidence.tx.to.is_some() && distinct_venues_touched >= 2 && received_only;
    let flagged_actor = flagged_label(&authority_address.to_string());
    let flagged_counterparty = evidence.tx.to.and_then(|to| flagged_label(&to.to_string()));
    let behavioral = BehavioralSignals {
        flagged_actor,
        flagged_counterparty,
        top_level_selector,
        contracts_created,
        distinct_venues_touched,
        received_only,
    };

    let intent_composition = compose_intent_composition(
        &l4,
        &l3.attribution,
        &evidence,
        options.classifier_version,
        operating_subject_deltas,
        has_registry_swap_event,
        registry_swap_event_count,
        authority_deltas,
        authority_acquired_nft,
        deployed_contract_count,
        dust_multipool_interaction,
    );
    let intents = vec![intent_composition.projected_intent.clone()];

    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H5",
            "analysis.rs:analyze_transaction",
            "stage start: build_usd_price_snapshot",
            serde_json::json!({ "has_price_rpc": options.price_rpc_url.is_some() }),
        );
    }
    // #endregion
    options.stage("L6 USD pricing");
    let (price_snapshot, price_warning) = match options.price_rpc_url {
        Some(rpc_url) => match build_usd_price_snapshot(
            rpc_url,
            chain_id,
            reconstruction.block_number,
            &evidence,
            options.registry,
        )
        .await
        {
            Ok(snapshot) => (Some(snapshot), None),
            Err(error) => (None, Some(error.to_string())),
        },
        None => (None, None),
    };
    // #region agent log
    {
        use crate::agent_debug;
        agent_debug::log(
            "H5",
            "analysis.rs:analyze_transaction",
            "stage done: build_usd_price_snapshot",
            serde_json::json!({
                "priced": price_snapshot.as_ref().map(|s| s.prices.len()).unwrap_or(0),
                "warning": price_warning.is_some(),
            }),
        );
    }
    // #endregion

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
    let gas_attribution = economic_policy.gas_attribution;
    let require_balance_diff = economic_policy.require_balance_diff_for_fot_or_rebasing;
    let economic_actor = intents.iter().find_map(|intent| intent.actor);
    let mut economic_builder = EconomicOutcomeBuilder::new(economic_policy).with_costs(gas_costs(
        chain_id,
        &evidence,
        &reconstruction.gas,
        gas_attribution,
        economic_actor,
    ));
    if let Some(snapshot) = price_snapshot.clone() {
        economic_builder = economic_builder.with_price_snapshot(snapshot);
    }
    options.stage("L6 economic outcome");
    let mut economic = economic_builder.build(&tvfg, &l3, &l4, &intents);
    if require_balance_diff {
        append_balance_diff_refusals(&mut economic, options.registry, chain_id, &evidence);
    }

    // Runtime invariant assertions (diagnostic, never panic in release)
    debug_assert_invariants(&tvfg, &l4, &intent_composition.projected_intent, &evidence);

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
        behavioral,
    })
}

/// Validate structural invariants after full pipeline.
///
/// These checks emit `tracing::warn!` on violation rather than panicking,
/// so the engine degrades gracefully while surfacing issues for debugging.
fn debug_assert_invariants(
    tvfg: &TVFG,
    l4: &L4Meaning,
    intent: &crate::l5_composition::Intent,
    evidence: &Evidence,
) {
    // 1. TVFG lane conservation: for each non-mint/burn lane,
    //    sum of node deltas should be zero (inflows = outflows)
    {
        use std::collections::BTreeMap;
        let mut lane_totals: BTreeMap<crate::l2_ledger::tvfg::LaneId, alloy_primitives::I256> =
            BTreeMap::new();
        for node in tvfg.nodes.values() {
            if node.id == tvfg.mint_source || node.id == tvfg.burn_sink {
                continue;
            }
            for (lane, delta) in &node.delta {
                *lane_totals
                    .entry(*lane)
                    .or_insert(alloy_primitives::I256::ZERO) += *delta;
            }
        }
        for (lane, total) in &lane_totals {
            if *total != alloy_primitives::I256::ZERO {
                tracing::warn!(
                    lane = ?lane,
                    imbalance = ?total,
                    "TVFG invariant violation: lane conservation failed (net delta ≠ 0)"
                );
            }
        }
    }

    // 2. Actor should have non-zero delta if economic movements exist
    if !evidence.movements.economic.is_empty() {
        if let Some(actor) = intent.actor {
            if let Some(node_id) = tvfg.by_address.get(&actor) {
                if let Some(node) = tvfg.nodes.get(node_id) {
                    let has_nonzero = node
                        .delta
                        .values()
                        .any(|v| *v != alloy_primitives::I256::ZERO);
                    if !has_nonzero {
                        tracing::warn!(
                            actor = ?actor,
                            "Actor election invariant: elected actor has zero net delta across all lanes"
                        );
                    }
                }
            }
        }
    }

    // 3. No economic movement edge should appear in more than one non-mechanism motif's evidence
    {
        use std::collections::BTreeMap;
        let mut edge_to_motif: BTreeMap<crate::l2_ledger::tvfg::EdgeId, Vec<u32>> = BTreeMap::new();
        for motif in &l4.motifs {
            if motif.mechanism {
                continue; // subordinated motifs are excluded from uniqueness check
            }
            for edge_id in motif.input_edges.iter().chain(motif.output_edges.iter()) {
                edge_to_motif.entry(*edge_id).or_default().push(motif.id);
            }
        }
        for (edge_id, motif_ids) in &edge_to_motif {
            if motif_ids.len() > 1 {
                tracing::warn!(
                    edge_id = edge_id,
                    motif_ids = ?motif_ids,
                    "Motif edge uniqueness violation: edge claimed by multiple non-mechanism motifs"
                );
            }
        }
    }

    // 4. Rule exhaustiveness: if economic movements exist but no intent was produced
    if !evidence.movements.economic.is_empty()
        && intent.kind == crate::l5_composition::IntentKind::UnknownComplexFlow
    {
        tracing::warn!(
            movement_count = evidence.movements.economic.len(),
            motif_count = l4.motifs.len(),
            "Rule exhaustiveness: economic movements exist but intent is Unclassified"
        );
    }
}

/// Append a `BalanceDiffRequired` refusal for each fee-on-transfer or rebasing
/// asset that moved in the transaction. Their TVFG transfer amount may not equal
/// the amount actually received/sent (FOT skims, stETH rebases), so any value
/// computed from the transfer is flagged as needing balance-diff evidence.
fn append_balance_diff_refusals(
    economic: &mut TransactionEconomicOutcome,
    registry: &dyn crate::registry::RegistryResolver,
    chain_id: u64,
    evidence: &Evidence,
) {
    use crate::l2_ledger::tvfg::LaneId;
    use crate::l6_economic::EconomicRefusal;
    use crate::registry::types::AssetRelationKind;
    use std::collections::BTreeSet;

    let block = evidence.tx.block_number;
    let mut flagged: BTreeSet<LaneId> = BTreeSet::new();
    for movement in &evidence.movements.economic {
        let lane = asset_lane_id(chain_id, &movement.asset);
        if flagged.contains(&lane) {
            continue;
        }
        let is_fot_or_rebasing = registry
            .resolve_asset(chain_id, movement.asset.clone(), block)
            .iter()
            .filter_map(|evidence_ref| registry.asset_relation_kind(evidence_ref))
            .any(|kind| {
                matches!(
                    kind,
                    AssetRelationKind::RebasingToken | AssetRelationKind::FeeOnTransferToken
                )
            });
        if is_fot_or_rebasing {
            flagged.insert(lane);
            economic
                .refusals
                .push(EconomicRefusal::balance_diff_required(
                    lane,
                    "fee-on-transfer/rebasing: transfer amount may differ from amount received",
                ));
        }
    }
}

fn gas_costs(
    chain_id: u64,
    evidence: &Evidence,
    gas: &GasAccounting,
    attribution: GasAttribution,
    actor: Option<Address>,
) -> Vec<EconomicCost> {
    let total_cost = gas.total_cost();
    if total_cost.is_zero() {
        return Vec::new();
    }
    vec![EconomicCost {
        payer: gas_payer(attribution, evidence.tx.from, actor),
        asset: asset_lane_id(chain_id, &AssetId::NativeEth),
        amount: total_cost,
        kind: EconomicCostKind::Gas,
    }]
}

/// Who the gas cost is attributed to, per policy. The payer determines whose
/// net-after-gas it is subtracted from (see `subject_cost_quote_value`);
/// `total_cost_quote_value` ignores payer, so gas is always reported.
fn gas_payer(
    attribution: GasAttribution,
    signer: Address,
    actor: Option<Address>,
) -> Option<Address> {
    match attribution {
        // Charge the signer who actually paid the base fee.
        GasAttribution::TxSigner => Some(signer),
        // Charge the elected economic actor (correct for bundlers/AA/meta-tx),
        // falling back to the signer when no actor is resolved.
        GasAttribution::EconomicActor => actor.or(Some(signer)),
        // Report-only: not attributed to any actor's net.
        GasAttribution::ReportOnly => None,
    }
}

#[cfg(test)]
mod gas_attribution_tests {
    use super::*;

    #[test]
    fn tx_signer_charges_the_signer() {
        let signer = Address::repeat_byte(0x11);
        let actor = Some(Address::repeat_byte(0x22));
        assert_eq!(
            gas_payer(GasAttribution::TxSigner, signer, actor),
            Some(signer)
        );
    }

    #[test]
    fn economic_actor_charges_the_actor_when_present() {
        let signer = Address::repeat_byte(0x11);
        let actor = Address::repeat_byte(0x22);
        assert_eq!(
            gas_payer(GasAttribution::EconomicActor, signer, Some(actor)),
            Some(actor)
        );
    }

    #[test]
    fn economic_actor_falls_back_to_signer_when_no_actor() {
        let signer = Address::repeat_byte(0x11);
        assert_eq!(
            gas_payer(GasAttribution::EconomicActor, signer, None),
            Some(signer)
        );
    }

    #[test]
    fn report_only_charges_nobody() {
        let signer = Address::repeat_byte(0x11);
        let actor = Some(Address::repeat_byte(0x22));
        assert_eq!(gas_payer(GasAttribution::ReportOnly, signer, actor), None);
    }
}
