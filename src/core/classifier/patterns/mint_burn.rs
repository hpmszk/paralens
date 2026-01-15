use crate::core::classifier::evidence::Evidence;
use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::TransactionContext;

pub struct MintBurnMatcher;

impl PatternMatcher for MintBurnMatcher {
    fn id(&self) -> &str {
        "mint_burn"
    }
    fn name(&self) -> &str {
        "Mint/Burn"
    }
    fn priority(&self) -> u32 {
        40
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let zero = registry.zero_address();
        let mint_burn: Vec<_> = ctx
            .subject_transfers()
            .filter(|t| t.from == zero || t.to == zero)
            .collect();
        if mint_burn.is_empty() {
            return None;
        }
        let mints: Vec<_> = mint_burn.iter().filter(|t| t.from == zero).collect();
        let burns: Vec<_> = mint_burn.iter().filter(|t| t.to == zero).collect();
        let summary = match (mints.len(), burns.len()) {
            (m, 0) if m == 1 => format!("Minted {} {}", mints[0].amount, mints[0].asset.symbol),
            (m, 0) => format!("Minted {} tokens", m),
            (0, b) if b == 1 => format!("Burned {} {}", burns[0].amount, burns[0].asset.symbol),
            (0, b) => format!("Burned {} tokens", b),
            (m, b) => format!("Minted {} and burned {} tokens", m, b),
        };
        let mut c = Classification::new(self.id(), self.name(), summary);
        for t in mint_burn {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}
