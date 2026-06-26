//! L5 intent composition.
//!
//! This layer consumes L4 motifs and semantic scopes, then applies the
//! deterministic ordered grammar in [`grammar`] to produce transaction-level
//! intents. L5 does not mutate or reinterpret earlier layers; it only composes
//! their claims into a stable top-level label.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::LaneId;
use crate::l3_structure::AttributionContext;
use crate::l4_meaning::L4Meaning;

pub mod build;
pub mod classify;
pub mod ctx;
pub mod grammar;
pub mod graph;
pub mod intent;
pub mod registry;
pub mod rule;
pub mod rules;

pub use graph::compose_intent_composition;
pub use intent::{
    Intent, IntentComposition, IntentFragment, IntentId, IntentKind, IntentProvenance, IntentStatus,
};
pub use registry::{default_rule_names, explain_rules, L5RuleExplanation};

/// Compose L4 motifs into deterministic transaction-level intents.
///
/// The current v1 grammar emits exactly one primary intent for the transaction.
/// Batch-shaped transactions are represented as one `Batch` intent containing
/// all non-approval primary motifs.
#[must_use]
pub fn compose_intents(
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
) -> Vec<Intent> {
    vec![
        graph::compose_intent_composition(
            l4,
            attribution,
            evidence,
            classifier_version,
            operating_subject_deltas,
            has_registry_swap_event,
            registry_swap_event_count,
            authority_deltas,
            authority_acquired_nft,
            deployed_contract_count,
            dust_multipool_interaction,
        )
        .projected_intent,
    ]
}
