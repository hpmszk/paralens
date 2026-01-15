use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::TransactionContext;

/// Enriches a transaction context with asset/address metadata.
pub struct TransactionEnricher<'a> {
    registry: &'a MetadataRegistry,
}

impl<'a> TransactionEnricher<'a> {
    pub fn new(registry: &'a MetadataRegistry) -> Self {
        Self { registry }
    }

    pub fn enrich(&self, mut ctx: TransactionContext) -> TransactionContext {
        for t in &mut ctx.transfers {
            t.asset = self.registry.enrich_asset(t.asset.clone());
        }
        ctx
    }

    pub fn enrich_owned(self, ctx: TransactionContext) -> TransactionContext {
        self.enrich(ctx)
    }
}
