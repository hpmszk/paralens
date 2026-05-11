//! L5 intent composition.
//!
//! This layer consumes L4 motifs and semantic scopes, then applies the
//! deterministic ordered grammar in [`grammar`] to produce transaction-level
//! intents. L5 does not mutate or reinterpret earlier layers; it only composes
//! their claims into a stable top-level label.

use crate::l1_evidence::Evidence;
use crate::l3_structure::AttributionContext;
use crate::l4_meaning::L4Meaning;

pub mod grammar;
pub mod intent;

pub use intent::{Intent, IntentId, IntentKind, IntentProvenance, IntentStatus};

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
) -> Vec<Intent> {
    vec![grammar::compose_primary_intent(
        &l4.motifs,
        &l4.semantic_scopes,
        evidence,
        attribution,
        classifier_version,
    )]
}
