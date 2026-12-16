//! Bridge rule registrations.
#![allow(dead_code)]

use crate::l4_meaning::MotifKind;
use crate::l5_composition::grammar;
use crate::l5_composition::intent::IntentKind;
use crate::l5_composition::rule::{GrammarRule, LegacyRule, SingleMotifRule};

pub(crate) fn rules() -> Vec<Box<dyn GrammarRule>> {
    vec![
        Box::new(LegacyRule::new(
            "bridge_deposit_with_transfers",
            grammar::rule_bridge_deposit_with_transfers,
        )),
        Box::new(SingleMotifRule::new(
            "bridge_deposit_local",
            MotifKind::BridgeDepositLocal,
            IntentKind::BridgeOutLocal,
        )),
        Box::new(SingleMotifRule::new(
            "bridge_withdraw_local",
            MotifKind::BridgeWithdrawLocal,
            IntentKind::BridgeInLocal,
        )),
    ]
}
