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
    /// How many logs decoded to a registry `Swap` event. Lets a rescue rule tell a
    /// single-hop routed swap (`== 1`) apart from a multi-hop one (`>= 2`) when the
    /// swap legs shattered (e.g. the output was delivered to an external recipient,
    /// so no exchange motif formed). `0` on fallback/diagnostic paths.
    pub(crate) registry_swap_event_count: usize,
    /// True when the authority (signer) received an NFT (ERC-721/1155) in this
    /// transaction — the actor acquired an NFT against a payment. Lets L5 recognise
    /// an NFT purchase/mint that L3/L4 only saw as transfers or a generic exchange.
    /// `false` on fallback/diagnostic paths.
    pub(crate) authority_acquired_nft: bool,
    /// How many contracts this transaction deployed (CREATE/CREATE2 frames). Lets L5
    /// recognise a deployment (factory/pair/token/attack-contract creation) even when
    /// `tx.to` is set. `0` on fallback/diagnostic paths.
    pub(crate) deployed_contract_count: usize,
    /// True when the signer called a contract that drove activity across multiple
    /// venues/pools but received only (no real outflow) — a probe/seed/harvest with
    /// no classifiable value outcome (the multi-pool interaction signature of an
    /// attacker/MEV setup). `false` on fallback/diagnostic paths.
    pub(crate) dust_multipool_interaction: bool,
}

/// True when `deltas` is profit-only: at least one strictly-positive lane and no
/// strictly-negative lane (the signature of arbitrage; a directional swap always
/// has a negative lane for the sold asset).
fn deltas_are_profit_only(deltas: &BTreeMap<LaneId, I256>) -> bool {
    let mut has_positive = false;
    for delta in deltas.values() {
        if delta.is_negative() {
            return false;
        }
        if delta.is_positive() {
            has_positive = true;
        }
    }
    has_positive
}

impl<'a> GrammarCtx<'a> {
    pub(crate) fn new(
        motifs: &'a [Motif],
        semantic_scopes: &'a BTreeMap<ScopeId, Vec<SemanticScope>>,
        attribution: &'a AttributionContext,
        classifier_version: u32,
        operating_subject_deltas: Option<BTreeMap<LaneId, I256>>,
        has_registry_swap_event: bool,
        registry_swap_event_count: usize,
        authority_deltas: Option<BTreeMap<LaneId, I256>>,
        authority_acquired_nft: bool,
        deployed_contract_count: usize,
        dust_multipool_interaction: bool,
    ) -> Self {
        // In a conduit/infrastructure-routed transaction (`tx.to` is a public
        // router/aggregator or a zero-net pass-through, so no economic operator is
        // elected), a detected cycle is the actor's arbitrage only if the signer
        // ends profit-only. When the signer instead nets a directional trade (sold
        // one asset, bought another), the "cycle" is a routing artifact — an
        // intermediate currency recycled between pools of a singleton AMM, an
        // aggregator's protocol-fee skim, or a multi-venue split route whose
        // intermediate hops (ETH/USDC/USDT/WETH passed pool→pool) L3 mis-reads as a
        // closed `StructuralRoundTrip` — and must not drive an `Arbitrage` label.
        // Drop such cycle / round-trip motifs (like a `mechanism` motif they remain
        // in the full L4 audit trail) so the swap rules see a clean multi-hop
        // exchange. When `tx.to` is a real operator (e.g. an MEV-bot executor elected
        // as operating subject) the round trip is kept; a genuine signer-arbitrage
        // via a public router (signer nets profit-only) is kept too.
        let suppress_routing_cycles = attribution.tx_to_is_infrastructure
            && !authority_deltas
                .as_ref()
                .is_some_and(deltas_are_profit_only);
        let mut sorted_motifs: Vec<&Motif> = motifs
            .iter()
            .filter(|motif| !motif.mechanism)
            .filter(|motif| {
                !suppress_routing_cycles
                    || !matches!(
                        motif.kind,
                        MotifKind::CyclicArbitrage
                            | MotifKind::CyclicExchange
                            | MotifKind::StructuralRoundTrip
                    )
            })
            .collect();
        sorted_motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
        Self {
            motifs: sorted_motifs,
            semantic_scopes,
            attribution,
            classifier_version,
            operating_subject_deltas,
            has_registry_swap_event,
            registry_swap_event_count,
            authority_acquired_nft,
            deployed_contract_count,
            dust_multipool_interaction,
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
