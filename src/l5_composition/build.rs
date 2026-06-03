//! Intent construction helpers shared by L5 grammar rules.

use alloy_primitives::Address;

use crate::l3_structure::ScopeId;
use crate::l4_meaning::{ClaimConfidence, Motif, MotifId, MotifKind, SemanticScopeKind};

use super::ctx::GrammarCtx;
use super::intent::{Intent, IntentKind, IntentProvenance, IntentStatus};

pub(crate) const ROOT_SCOPE_ID: ScopeId = 0;
pub(crate) const GRAMMAR_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy)]
pub(crate) struct IntentBuilder<'a, 'ctx> {
    ctx: &'a GrammarCtx<'ctx>,
}

impl<'a, 'ctx> IntentBuilder<'a, 'ctx> {
    pub(crate) fn new(ctx: &'a GrammarCtx<'ctx>) -> Self {
        Self { ctx }
    }

    pub(crate) fn build_intent(
        self,
        kind: IntentKind,
        primary: Vec<&'ctx Motif>,
        secondary: Vec<&'ctx Motif>,
        status_override: Option<IntentStatus>,
    ) -> Intent {
        let status = status_override.unwrap_or_else(|| status_from_primary(&primary));
        let primary_motifs = motif_ids(primary.iter().copied());
        let secondary_motifs = motif_ids(secondary.into_iter());
        let actor = resolve_actor(self.ctx, &primary);

        Intent {
            id: 0,
            kind,
            status,
            confidence: confidence_for_status(status),
            primary_motifs,
            secondary_motifs,
            actor,
            scope_id: ROOT_SCOPE_ID,
            provenance: IntentProvenance {
                grammar_version: GRAMMAR_VERSION,
                classifier_version: self.ctx.classifier_version,
                matched_rule: None,
                rule_version: None,
            },
        }
    }

    pub(crate) fn build_empty_value_intent(self, kind: IntentKind) -> Intent {
        Intent {
            id: 0,
            kind,
            status: IntentStatus::Proven,
            confidence: ClaimConfidence::High,
            primary_motifs: Vec::new(),
            secondary_motifs: Vec::new(),
            actor: None,
            scope_id: ROOT_SCOPE_ID,
            provenance: IntentProvenance {
                grammar_version: GRAMMAR_VERSION,
                classifier_version: self.ctx.classifier_version,
                matched_rule: None,
                rule_version: None,
            },
        }
    }
}

pub(crate) fn status_from_primary(primary: &[&Motif]) -> IntentStatus {
    if primary
        .iter()
        .any(|motif| motif.status == crate::l4_meaning::MotifStatus::Refused)
    {
        return IntentStatus::Refused;
    }
    if !primary.is_empty()
        && primary
            .iter()
            .all(|motif| motif.status == crate::l4_meaning::MotifStatus::Proven)
    {
        return IntentStatus::Proven;
    }
    IntentStatus::PartiallyProven
}

pub(crate) fn confidence_for_status(status: IntentStatus) -> ClaimConfidence {
    match status {
        IntentStatus::Proven => ClaimConfidence::High,
        IntentStatus::PartiallyProven => ClaimConfidence::Medium,
        IntentStatus::Refused | IntentStatus::Unsupported | IntentStatus::UnknownComplex => {
            ClaimConfidence::Low
        }
    }
}

pub(crate) fn resolve_actor(ctx: &GrammarCtx<'_>, primary: &[&Motif]) -> Option<Address> {
    root_single_user_operation_sender(ctx)
        .or_else(|| {
            primary
                .iter()
                .any(|motif| motif.kind == MotifKind::TaxExtraction)
                .then_some(ctx.attribution.tx_signer)
        })
        .or_else(|| {
            primary
                .iter()
                .filter_map(|motif| motif.actor.map(|actor| (motif.id, actor)))
                .min_by_key(|(id, _)| *id)
                .map(|(_, actor)| actor)
        })
        .or_else(|| ctx.attribution.beneficiary_candidates.first().copied())
        .or(ctx.attribution.authority_subject)
        .or(ctx.attribution.account_sender)
        .or(Some(ctx.attribution.tx_signer))
}

pub(crate) fn root_single_user_operation_sender(ctx: &GrammarCtx<'_>) -> Option<Address> {
    ctx.semantic_scopes
        .get(&ROOT_SCOPE_ID)?
        .iter()
        .find_map(|scope| match scope.kind {
            SemanticScopeKind::SingleUserOperation { sender, .. } => Some(sender),
            _ => None,
        })
}

pub(crate) fn motif_ids<'a>(motifs: impl Iterator<Item = &'a Motif>) -> Vec<MotifId> {
    let mut ids: Vec<_> = motifs.map(|motif| motif.id).collect();
    ids.sort();
    ids.dedup();
    ids
}
