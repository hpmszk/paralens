//! V2 intent composition graph.

use crate::l1_evidence::Evidence;
use crate::l3_structure::AttributionContext;
use crate::l4_meaning::{ClaimConfidence, L4Meaning, Motif, MotifKind, MotifStatus};

use super::grammar;
use super::intent::{
    IntentComposition, IntentFragment, IntentKind, IntentProvenance, IntentStatus,
};

const GRAPH_VERSION: u32 = 2;

#[must_use]
pub fn compose_intent_composition(
    l4: &L4Meaning,
    attribution: &AttributionContext,
    evidence: &Evidence,
    classifier_version: u32,
) -> IntentComposition {
    let projected_intent = grammar::compose_primary_intent(
        &l4.motifs,
        &l4.semantic_scopes,
        evidence,
        attribution,
        classifier_version,
    );
    let mut fragments = arbitrage_fragments(&l4.motifs);
    if fragments.is_empty() {
        fragments.push(IntentFragment {
            id: 0,
            kind: projected_intent.kind,
            status: projected_intent.status,
            confidence: projected_intent.confidence,
            primary_motifs: projected_intent.primary_motifs.clone(),
            secondary_motifs: projected_intent.secondary_motifs.clone(),
            actor: projected_intent.actor,
            scope_id: projected_intent.scope_id,
        });
    }

    IntentComposition {
        id: 0,
        fragments,
        projected_intent,
        provenance: IntentProvenance {
            grammar_version: GRAPH_VERSION,
            classifier_version,
        },
    }
}

fn arbitrage_fragments(motifs: &[Motif]) -> Vec<IntentFragment> {
    let flash = motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::FlashLoan);
    let arb = motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::CyclicArbitrage)
        .or_else(|| {
            motifs
                .iter()
                .find(|motif| motif.kind == MotifKind::CrossPoolPriceConvergence)
        });
    let Some(arb) = arb else {
        return Vec::new();
    };

    let mut primary = vec![arb.id];
    let mut secondary = Vec::new();
    let kind = if let Some(flash) = flash {
        primary.insert(0, flash.id);
        IntentKind::FlashFundedArbitrage
    } else {
        IntentKind::AtomicArbitrage
    };
    secondary.extend(
        motifs
            .iter()
            .filter(|motif| !primary.contains(&motif.id))
            .map(|motif| motif.id),
    );
    let status = if primary.iter().all(|motif_id| {
        motifs
            .iter()
            .find(|motif| motif.id == *motif_id)
            .is_some_and(|motif| motif.status == MotifStatus::Proven)
    }) {
        IntentStatus::Proven
    } else {
        IntentStatus::PartiallyProven
    };
    vec![IntentFragment {
        id: 0,
        kind,
        status,
        confidence: match status {
            IntentStatus::Proven => ClaimConfidence::High,
            IntentStatus::PartiallyProven => ClaimConfidence::Medium,
            IntentStatus::Refused | IntentStatus::Unsupported | IntentStatus::UnknownComplex => {
                ClaimConfidence::Low
            }
        },
        primary_motifs: primary,
        secondary_motifs: secondary,
        actor: arb.actor.or_else(|| flash.and_then(|motif| motif.actor)),
        scope_id: arb.scope_id,
    }]
}
