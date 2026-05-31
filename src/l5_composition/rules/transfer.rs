//! Transfer and native wrapping rule registrations.
#![allow(dead_code)]

use crate::l5_composition::grammar;
use crate::l5_composition::rule::{GrammarRule, LegacyRule};

pub(crate) fn rules() -> Vec<Box<dyn GrammarRule>> {
    vec![
        Box::new(LegacyRule::new(
            "simple_transfer",
            grammar::rule_simple_transfer,
        )),
        Box::new(LegacyRule::new(
            "native_unwrap_with_transfers",
            grammar::rule_unwrap_with_transfers,
        )),
        Box::new(LegacyRule::new(
            "native_unwrap_only",
            grammar::rule_native_unwrap_only,
        )),
        Box::new(LegacyRule::new(
            "native_wrap_only",
            grammar::rule_native_wrap_only,
        )),
        Box::new(LegacyRule::new(
            "batch_transfer",
            grammar::rule_batch_transfer,
        )),
    ]
}
