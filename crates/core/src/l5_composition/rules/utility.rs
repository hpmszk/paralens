//! Utility placeholder for non-DeFi domain-specific L5 rules.

use crate::l5_composition::rule::GrammarRule;

pub(crate) fn rules() -> Vec<Box<dyn GrammarRule>> {
    Vec::new()
}
