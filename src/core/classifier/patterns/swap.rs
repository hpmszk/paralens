use crate::core::classifier::evidence::Evidence;
use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::{AssetKind, TransactionContext};
use std::collections::HashSet;

pub struct SwapMatcher;

impl PatternMatcher for SwapMatcher {
    fn id(&self) -> &str {
        "swap"
    }
    fn name(&self) -> &str {
        "Token Swap"
    }
    fn priority(&self) -> u32 {
        80
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let incoming: Vec<_> = ctx.incoming().collect();
        let outgoing: Vec<_> = ctx.outgoing().collect();
        if incoming.is_empty() || outgoing.is_empty() {
            return None;
        }
        let mut assets = HashSet::new();
        for t in incoming.iter().chain(outgoing.iter()) {
            assets.insert(&t.asset.id);
        }
        if assets.len() < 2 {
            return None;
        }
        for asset_id in &assets {
            if !asset_id.is_fungible() {
                return None;
            }
            let kind = registry.get_asset_kind(asset_id);
            if kind != AssetKind::Fungible && kind != AssetKind::Wrapped {
                return None;
            }
        }
        for t in incoming.iter().chain(outgoing.iter()) {
            if t.involves_zero() {
                return None;
            }
        }
        let out_str: Vec<_> = outgoing.iter().map(|t| format!("{} {}", t.amount, t.asset.symbol)).collect();
        let in_str: Vec<_> = incoming.iter().map(|t| format!("{} {}", t.amount, t.asset.symbol)).collect();
        let summary = format!("Swapped {} for {}", out_str.join(" + "), in_str.join(" + "));
        let mut c = Classification::new(self.id(), self.name(), summary);
        for t in incoming.iter().chain(outgoing.iter()) {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}
