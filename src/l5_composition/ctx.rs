//! L5 grammar context and motif query helpers.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l2_ledger::tvfg::LaneId;
use crate::l3_structure::{AttributionContext, ScopeId};
use crate::l4_meaning::{Motif, MotifKind, SemanticScope};

use super::build::IntentBuilder;
use super::classify::{is_approval_kind, is_value_kind};
use super::intent::{Intent, IntentKind, IntentStatus};

#[derive(Debug)]
pub(crate) struct GrammarCtx<'a> {
    pub(crate) motifs: Vec<&'a Motif>,
    pub(crate) semantic_scopes: &'a BTreeMap<ScopeId, Vec<SemanticScope>>,
    pub(crate) attribution: &'a AttributionContext,
    pub(crate) classifier_version: u32,
    /// Whole-transaction net inventory deltas (per asset lane) of the operating
    /// contract, when one is present. Populated from the TVFG node delta at the
    /// L5 call site. Lets a rule detect profit-only outcomes (an actor that
    /// gained value with no net outflow — the signature of arbitrage). `None`
    /// when there is no operating contract or on fallback/diagnostic paths.
    pub(crate) operating_subject_deltas: Option<BTreeMap<LaneId, I256>>,
    /// True if any log decoded to a registry `Swap` event. A "trading happened"
    /// signal used to recognise arbitrage when L3 could not assemble the swap
    /// legs into an exchange motif. `false` on fallback/diagnostic paths.
    pub(crate) has_registry_swap_event: bool,
}

impl<'a> GrammarCtx<'a> {
    pub(crate) fn new(
        motifs: &'a [Motif],
        semantic_scopes: &'a BTreeMap<ScopeId, Vec<SemanticScope>>,
        attribution: &'a AttributionContext,
        classifier_version: u32,
        operating_subject_deltas: Option<BTreeMap<LaneId, I256>>,
        has_registry_swap_event: bool,
    ) -> Self {
        let mut sorted_motifs: Vec<&Motif> = motifs
            .iter()
            .filter(|motif| !motif.mechanism)
            .collect();
        sorted_motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
        Self {
            motifs: sorted_motifs,
            semantic_scopes,
            attribution,
            classifier_version,
            operating_subject_deltas,
            has_registry_swap_event,
        }
    }

    pub(crate) fn query(&self) -> MotifQuery<'_, 'a> {
        MotifQuery { ctx: self }
    }

    pub(crate) fn motifs_of_kind(&self, kind: MotifKind) -> Vec<&'a Motif> {
        self.query().kind(kind)
    }

    pub(crate) fn approval_motifs(&self) -> Vec<&'a Motif> {
        self.query().approvals()
    }

    pub(crate) fn value_motifs(&self) -> Vec<&'a Motif> {
        self.query().values()
    }

    pub(crate) fn other_value_motifs(&self, kind: MotifKind) -> Vec<&'a Motif> {
        self.value_motifs()
            .into_iter()
            .filter(|motif| motif.kind != kind)
            .collect()
    }

    pub(crate) fn build_intent(
        &self,
        kind: IntentKind,
        primary: Vec<&'a Motif>,
        secondary: Vec<&'a Motif>,
        status_override: Option<IntentStatus>,
    ) -> Intent {
        IntentBuilder::new(self).build_intent(kind, primary, secondary, status_override)
    }

    pub(crate) fn build_empty_value_intent(&self, kind: IntentKind) -> Intent {
        IntentBuilder::new(self).build_empty_value_intent(kind)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MotifQuery<'ctx, 'motif> {
    ctx: &'ctx GrammarCtx<'motif>,
}

impl<'ctx, 'motif> MotifQuery<'ctx, 'motif> {
    pub(crate) fn kind(self, kind: MotifKind) -> Vec<&'motif Motif> {
        self.ctx
            .motifs
            .iter()
            .copied()
            .filter(|motif| motif.kind == kind)
            .collect()
    }

    pub(crate) fn approvals(self) -> Vec<&'motif Motif> {
        self.ctx
            .motifs
            .iter()
            .copied()
            .filter(|motif| is_approval_kind(motif.kind))
            .collect()
    }

    pub(crate) fn values(self) -> Vec<&'motif Motif> {
        self.ctx
            .motifs
            .iter()
            .copied()
            .filter(|motif| is_value_kind(motif.kind))
            .collect()
    }
}
