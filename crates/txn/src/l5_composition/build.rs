//! Intent construction helpers shared by L5 grammar rules.

use alloy_primitives::Address;

use crate::l3_structure::ScopeId;
use crate::l4_meaning::{ClaimConfidence, Motif, MotifId, SemanticScopeKind};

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
        let structural_proof = primary
            .iter()
            .any(|motif| motif.status == crate::l4_meaning::MotifStatus::StructurallyClosed);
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
                structural_proof,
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
                structural_proof: false,
            },
        }
    }
}

pub(crate) fn status_from_primary(primary: &[&Motif]) -> IntentStatus {
    use crate::l4_meaning::MotifStatus;

    if primary
        .iter()
        .any(|motif| motif.status == MotifStatus::Refused)
    {
        return IntentStatus::Refused;
    }
    if primary.is_empty() {
        return IntentStatus::PartiallyProven;
    }
    // A `StructurallyClosed` motif is, by definition, closed by structural
    // invariants (edge closure, ordered execution, lane neutrality, profitable
    // cycle). That is conclusive proof of the value shape; the only thing a
    // registry event would add is the protocol *name*, which we record as a
    // provenance signal (`IntentProvenance::structural_proof`) rather than a
    // confidence penalty. So treat `Proven` and `StructurallyClosed` primaries
    // as equally conclusive for status, while `Candidate` (a genuinely
    // unresolved/non-primary motif) still yields `PartiallyProven`.
    let all_conclusive = primary.iter().all(|motif| {
        matches!(
            motif.status,
            MotifStatus::Proven | MotifStatus::StructurallyClosed
        ) && motif.refusal_reasons.is_empty()
    });
    if all_conclusive {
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

/// Resolve the economic actor for the projected (transaction-level) intent.
///
/// The actor is a *transaction-level* principal, not a per-scope participant, so
/// it is resolved from the transaction envelope rather than trusting the
/// per-scope motif actor (which, for MEV/aggregator routes, is frequently a
/// mid-flow intermediary such as a V4 hook, an LP pool, or an executor contract).
///
/// Order of preference:
/// 1. ERC-4337 UserOperation sender (authoritative when present).
/// 2. The operating contract (`tx.to` when it is a non-infrastructure contract
///    that re-dispatches value) — the economic operator for bot/DCA/private
///    contract transactions.
/// 3. A primary motif actor that is itself a transaction principal (the signer,
///    `tx.to`, or a declared beneficiary) — keeps the correct actor for ordinary
///    user transactions where the user participates directly.
/// 4. A declared (non-infrastructure) beneficiary, then the authority/signer.
pub(crate) fn resolve_actor(ctx: &GrammarCtx<'_>, primary: &[&Motif]) -> Option<Address> {
    if let Some(sender) = root_single_user_operation_sender(ctx) {
        return Some(sender);
    }

    let attribution = ctx.attribution;
    let authority = attribution
        .authority_subject
        .unwrap_or(attribution.tx_signer);

    if let Some(operating) = attribution.operating_subject {
        return Some(operating);
    }

    // `tx.to` is normally a transaction principal, but not when it is registered
    // infrastructure (a gateway/router pass-through) or a zero-net conduit. A
    // protocol event may name the gateway as its `to`/`user` (e.g. Aave ETH-gateway
    // withdrawals); excluding it here makes actor election fall through to the EOA
    // signer instead.
    let is_principal = |addr: Address| -> bool {
        addr == authority
            || (Some(addr) == attribution.tx_to && !attribution.tx_to_is_infrastructure)
            || attribution.beneficiary_candidates.contains(&addr)
    };

    primary
        .iter()
        .filter_map(|motif| motif.actor.map(|actor| (motif.id, actor)))
        .filter(|(_, actor)| is_principal(*actor))
        .min_by_key(|(id, _)| *id)
        .map(|(_, actor)| actor)
        .or_else(|| attribution.beneficiary_candidates.first().copied())
        .or(attribution.account_sender)
        .or(Some(authority))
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
