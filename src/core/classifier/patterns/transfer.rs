use crate::core::classifier::evidence::Evidence;
use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::{AssetKind, TransactionContext};

pub struct SimpleTransferMatcher;

impl PatternMatcher for SimpleTransferMatcher {
    fn id(&self) -> &str {
        "simple_transfer"
    }
    fn name(&self) -> &str {
        "Simple Transfer"
    }
    fn priority(&self) -> u32 {
        50
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let subject: Vec<_> = ctx.subject_transfers().collect();
        if subject.len() != 2 {
            return None;
        }
        let incoming: Vec<_> = ctx.incoming().collect();
        let outgoing: Vec<_> = ctx.outgoing().collect();
        if incoming.len() != 1 || outgoing.len() != 1 {
            return None;
        }
        let in_t = incoming[0];
        let out_t = outgoing[0];
        if in_t.asset.id != out_t.asset.id || !in_t.asset.id.is_fungible() {
            return None;
        }
        if in_t.involves_zero() || out_t.involves_zero() {
            return None;
        }
        if registry.get_asset_kind(&in_t.asset.id) != AssetKind::Fungible {
            return None;
        }
        let summary = format!(
            "Transferred {} {} (received from {}, sent to {})",
            out_t.amount, out_t.asset.symbol, in_t.from, out_t.to
        );
        Some(
            Classification::new(self.id(), self.name(), summary)
                .with_evidence(Evidence::transfer(in_t.index))
                .with_evidence(Evidence::transfer(out_t.index))
                .with_evidence(Evidence::asset_kind(in_t.asset.id.clone(), AssetKind::Fungible)),
        )
    }
}

pub struct IncomingTransferMatcher;

impl PatternMatcher for IncomingTransferMatcher {
    fn id(&self) -> &str {
        "incoming_transfer"
    }
    fn name(&self) -> &str {
        "Incoming Transfer"
    }
    fn priority(&self) -> u32 {
        60
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let incoming: Vec<_> = ctx.incoming().collect();
        let outgoing: Vec<_> = ctx.outgoing().collect();
        if incoming.len() != 1 || !outgoing.is_empty() {
            return None;
        }
        let t = incoming[0];
        if !t.asset.id.is_fungible() || t.involves_zero() {
            return None;
        }
        if registry.get_asset_kind(&t.asset.id) != AssetKind::Fungible {
            return None;
        }
        let summary = format!("Received {} {} from {}", t.amount, t.asset.symbol, t.from);
        Some(
            Classification::new(self.id(), self.name(), summary)
                .with_evidence(Evidence::transfer(t.index))
                .with_evidence(Evidence::asset_kind(t.asset.id.clone(), AssetKind::Fungible)),
        )
    }
}

pub struct OutgoingTransferMatcher;

impl PatternMatcher for OutgoingTransferMatcher {
    fn id(&self) -> &str {
        "outgoing_transfer"
    }
    fn name(&self) -> &str {
        "Outgoing Transfer"
    }
    fn priority(&self) -> u32 {
        60
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let incoming: Vec<_> = ctx.incoming().collect();
        let outgoing: Vec<_> = ctx.outgoing().collect();
        if outgoing.len() != 1 || !incoming.is_empty() {
            return None;
        }
        let t = outgoing[0];
        if !t.asset.id.is_fungible() || t.involves_zero() {
            return None;
        }
        if registry.get_asset_kind(&t.asset.id) != AssetKind::Fungible {
            return None;
        }
        let summary = format!("Sent {} {} to {}", t.amount, t.asset.symbol, t.to);
        Some(
            Classification::new(self.id(), self.name(), summary)
                .with_evidence(Evidence::transfer(t.index))
                .with_evidence(Evidence::asset_kind(t.asset.id.clone(), AssetKind::Fungible)),
        )
    }
}
