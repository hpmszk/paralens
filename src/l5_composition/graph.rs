//! V2 intent composition graph.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::LaneId;
use crate::l3_structure::AttributionContext;
use crate::l4_meaning::L4Meaning;

use super::build::GRAMMAR_VERSION;
use super::ctx::GrammarCtx;
use super::grammar;
use super::intent::{IntentComposition, IntentProvenance};
use super::registry::get_default_rule_set;
use super::rule::default_fragment;

#[must_use]
pub fn compose_intent_composition(
    l4: &L4Meaning,
    attribution: &AttributionContext,
    evidence: &Evidence,
    classifier_version: u32,
    operating_subject_deltas: Option<BTreeMap<LaneId, I256>>,
    has_registry_swap_event: bool,
    registry_swap_event_count: usize,
    authority_deltas: Option<BTreeMap<LaneId, I256>>,
    authority_acquired_nft: bool,
    deployed_contract_count: usize,
    dust_multipool_interaction: bool,
) -> IntentComposition {
    let ctx = GrammarCtx::new(
        &l4.motifs,
        &l4.semantic_scopes,
        attribution,
        classifier_version,
        operating_subject_deltas,
        has_registry_swap_event,
        registry_swap_event_count,
        authority_deltas,
        authority_acquired_nft,
        deployed_contract_count,
        dust_multipool_interaction,
    );
    let matched = if evidence.tx.to.is_none() && ctx.motifs.is_empty() {
        None
    } else {
        get_default_rule_set().evaluate(&ctx)
    };
    let projected_intent = matched
        .as_ref()
        .map(|m| m.intent.clone())
        .unwrap_or_else(|| {
            grammar::compose_primary_intent(
                &l4.motifs,
                &l4.semantic_scopes,
                evidence,
                attribution,
                classifier_version,
            )
        });
    let mut fragments = matched.map(|m| m.extra_fragments).unwrap_or_default();
    if fragments.is_empty() {
        fragments.push(default_fragment(&projected_intent));
    }

    let matched_rule = projected_intent.provenance.matched_rule.clone();
    let rule_version = projected_intent.provenance.rule_version;
    let structural_proof = projected_intent.provenance.structural_proof;

    IntentComposition {
        id: 0,
        fragments,
        projected_intent,
        provenance: IntentProvenance {
            grammar_version: GRAMMAR_VERSION,
            classifier_version,
            matched_rule,
            rule_version,
            structural_proof,
        },
    }
}
