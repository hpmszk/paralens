use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::classifier::patterns::{
    FlashLoanMatcher, IncomingTransferMatcher, LendingRepayMatcher, LiquidationMatcher,
    MintBurnMatcher, NftMintMatcher, NftTransferMatcher, OutgoingTransferMatcher,
    SimpleTransferMatcher, SwapMatcher, VaultDepositMatcher, VaultWithdrawalMatcher,
};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::TransactionContext;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ClassificationResult {
    Classified(Classification),
    Unknown { reason: String },
}

impl ClassificationResult {
    pub fn unknown(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: reason.into(),
        }
    }

    pub fn is_classified(&self) -> bool {
        matches!(self, Self::Classified(_))
    }

    pub fn classification(&self) -> Option<&Classification> {
        match self {
            Self::Classified(c) => Some(c),
            Self::Unknown { .. } => None,
        }
    }
}

pub struct ClassificationEngine {
    matchers: Vec<Box<dyn PatternMatcher>>,
}

impl Default for ClassificationEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ClassificationEngine {
    pub fn new() -> Self {
        let mut matchers: Vec<Box<dyn PatternMatcher>> = vec![
            Box::new(FlashLoanMatcher),
            Box::new(VaultDepositMatcher),
            Box::new(VaultWithdrawalMatcher),
            Box::new(LendingRepayMatcher),
            Box::new(LiquidationMatcher),
            Box::new(NftMintMatcher),
            Box::new(SwapMatcher),
            Box::new(NftTransferMatcher),
            Box::new(IncomingTransferMatcher),
            Box::new(OutgoingTransferMatcher),
            Box::new(SimpleTransferMatcher),
            Box::new(MintBurnMatcher),
        ];
        matchers.sort_by_key(|m| std::cmp::Reverse(m.priority()));
        Self { matchers }
    }

    pub fn with_matchers(matchers: Vec<Box<dyn PatternMatcher>>) -> Self {
        let mut matchers = matchers;
        matchers.sort_by_key(|m| std::cmp::Reverse(m.priority()));
        Self { matchers }
    }

    pub fn add_matcher(&mut self, matcher: Box<dyn PatternMatcher>) {
        self.matchers.push(matcher);
        self.matchers.sort_by_key(|m| std::cmp::Reverse(m.priority()));
    }

    pub fn classify(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
    ) -> ClassificationResult {
        if !ctx.success {
            return ClassificationResult::unknown("Transaction failed");
        }
        if ctx.transfers.is_empty() {
            return ClassificationResult::unknown("No transfers found");
        }
        let analysis = FlowAnalysis::from_transfers(&ctx.transfers);
        for matcher in &self.matchers {
            if let Some(c) = matcher.matches(ctx, registry, &analysis) {
                log::debug!(
                    "Transaction classified: {} confidence={:.2}",
                    c.pattern,
                    c.confidence
                );
                return ClassificationResult::Classified(c);
            }
        }
        ClassificationResult::unknown("No pattern matched")
    }

    pub fn available_patterns(&self) -> Vec<(&str, &str, u32)> {
        self.matchers
            .iter()
            .map(|m| (m.id(), m.name(), m.priority()))
            .collect()
    }
}
