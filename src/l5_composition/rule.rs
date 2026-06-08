//! Rule engine primitives for the L5 grammar.

use std::sync::Arc;

use crate::l4_meaning::{MotifKind, MotifStatus};

use super::build::confidence_for_status;
use super::ctx::GrammarCtx;
use super::intent::{Intent, IntentFragment, IntentKind, IntentStatus};

pub(crate) const DEFAULT_RULE_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub(crate) struct MatchResult {
    pub(crate) intent: Intent,
    pub(crate) extra_fragments: Vec<IntentFragment>,
}

impl MatchResult {
    pub(crate) fn primary(intent: Intent) -> Self {
        Self {
            intent,
            extra_fragments: Vec::new(),
        }
    }

    pub(crate) fn with_fragments(mut self, extra_fragments: Vec<IntentFragment>) -> Self {
        self.extra_fragments = extra_fragments;
        self
    }
}

pub(crate) trait GrammarRule: Send + Sync {
    fn name(&self) -> &'static str;

    fn version(&self) -> u32 {
        DEFAULT_RULE_VERSION
    }

    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult>;
}

pub(crate) type RuleFn = for<'a> fn(&GrammarCtx<'a>) -> Option<Intent>;
pub(crate) type FragmentFn = fn(&Intent, &GrammarCtx<'_>) -> Vec<IntentFragment>;

pub(crate) struct LegacyRule {
    name: &'static str,
    matcher: RuleFn,
    fragments: Option<FragmentFn>,
}

impl LegacyRule {
    pub(crate) const fn new(name: &'static str, matcher: RuleFn) -> Self {
        Self {
            name,
            matcher,
            fragments: None,
        }
    }

    pub(crate) const fn with_fragments(
        name: &'static str,
        matcher: RuleFn,
        fragments: FragmentFn,
    ) -> Self {
        Self {
            name,
            matcher,
            fragments: Some(fragments),
        }
    }
}

impl GrammarRule for LegacyRule {
    fn name(&self) -> &'static str {
        self.name
    }

    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        let mut intent = (self.matcher)(ctx)?;
        intent.provenance.matched_rule = Some(self.name().to_string());
        intent.provenance.rule_version = Some(self.version());
        let fragments = self
            .fragments
            .map(|build_fragments| build_fragments(&intent, ctx))
            .unwrap_or_default();
        Some(MatchResult::primary(intent).with_fragments(fragments))
    }
}

pub(crate) struct SingleMotifRule {
    name: &'static str,
    motif_kind: MotifKind,
    intent_kind: IntentKind,
}

impl SingleMotifRule {
    pub(crate) const fn new(
        name: &'static str,
        motif_kind: MotifKind,
        intent_kind: IntentKind,
    ) -> Self {
        Self {
            name,
            motif_kind,
            intent_kind,
        }
    }
}

impl GrammarRule for SingleMotifRule {
    fn name(&self) -> &'static str {
        self.name
    }

    fn try_match(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        let motifs = ctx.motifs_of_kind(self.motif_kind);
        if motifs.len() != 1 || ctx.value_motifs().len() != 1 {
            return None;
        }

        let mut intent = ctx.build_intent(self.intent_kind, motifs, Vec::new(), None);
        intent.provenance.matched_rule = Some(self.name().to_string());
        intent.provenance.rule_version = Some(self.version());
        Some(MatchResult::primary(intent))
    }
}

#[derive(Clone, Default)]
pub(crate) struct RuleSet {
    rules: Arc<Vec<Box<dyn GrammarRule>>>,
}

impl RuleSet {
    pub(crate) fn new(rules: Vec<Box<dyn GrammarRule>>) -> Self {
        Self {
            rules: Arc::new(rules),
        }
    }

    pub(crate) fn evaluate(&self, ctx: &GrammarCtx<'_>) -> Option<MatchResult> {
        self.rules.iter().find_map(|rule| rule.try_match(ctx))
    }

    pub(crate) fn explain(&self, ctx: &GrammarCtx<'_>) -> Vec<RuleExplanation> {
        self.rules
            .iter()
            .map(|rule| RuleExplanation {
                name: rule.name(),
                version: rule.version(),
                matched: rule.try_match(ctx).is_some(),
            })
            .collect()
    }

    pub(crate) fn rule_names(&self) -> Vec<&'static str> {
        self.rules.iter().map(|rule| rule.name()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleExplanation {
    pub(crate) name: &'static str,
    pub(crate) version: u32,
    pub(crate) matched: bool,
}

#[derive(Default)]
pub(crate) struct RuleSetBuilder {
    rules: Vec<Box<dyn GrammarRule>>,
}

impl RuleSetBuilder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn rule<R>(mut self, rule: R) -> Self
    where
        R: GrammarRule + 'static,
    {
        self.rules.push(Box::new(rule));
        self
    }

    pub(crate) fn extend(mut self, rules: Vec<Box<dyn GrammarRule>>) -> Self {
        self.rules.extend(rules);
        self
    }

    pub(crate) fn build(self) -> RuleSet {
        RuleSet::new(self.rules)
    }
}

pub(crate) fn default_fragment(intent: &Intent) -> IntentFragment {
    IntentFragment {
        id: 0,
        kind: intent.kind,
        status: intent.status,
        confidence: intent.confidence,
        primary_motifs: intent.primary_motifs.clone(),
        secondary_motifs: intent.secondary_motifs.clone(),
        actor: intent.actor,
        scope_id: intent.scope_id,
    }
}

pub(crate) fn arbitrage_fragments(_intent: &Intent, ctx: &GrammarCtx<'_>) -> Vec<IntentFragment> {
    let flash = ctx
        .motifs
        .iter()
        .copied()
        .find(|motif| motif.kind == MotifKind::FlashLoan);
    let arb = ctx
        .motifs
        .iter()
        .copied()
        .find(|motif| motif.kind == MotifKind::CyclicArbitrage)
        .or_else(|| {
            ctx.motifs
                .iter()
                .copied()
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
        ctx.motifs
            .iter()
            .filter(|motif| !primary.contains(&motif.id))
            .map(|motif| motif.id),
    );
    let status = if primary.iter().all(|motif_id| {
        ctx.motifs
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
        confidence: confidence_for_status(status),
        primary_motifs: primary,
        secondary_motifs: secondary,
        actor: arb.actor.or_else(|| flash.and_then(|motif| motif.actor)),
        scope_id: arb.scope_id,
    }]
}
