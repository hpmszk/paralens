//! Control-flow and catch-all rule registrations.
#![allow(dead_code)]

use crate::l5_composition::grammar;
use crate::l5_composition::rule::{GrammarRule, LegacyRule};

pub(crate) fn early_rules() -> Vec<Box<dyn GrammarRule>> {
    vec![
        Box::new(LegacyRule::new(
            "transaction_reverted",
            grammar::rule_transaction_reverted,
        )),
        Box::new(LegacyRule::new(
            "multi_user_operation_unsupported",
            grammar::rule_multi_user_operation_unsupported,
        )),
    ]
}

