//! NFT rule registrations.
#![allow(dead_code)]

use crate::l4_meaning::MotifKind;
use crate::l5_composition::grammar;
use crate::l5_composition::intent::IntentKind;
use crate::l5_composition::rule::{GrammarRule, LegacyRule, SingleMotifRule};

pub(crate) fn rules() -> Vec<Box<dyn GrammarRule>> {
    vec![
        Box::new(LegacyRule::new(
            "nft_sale_with_transfers",
            grammar::rule_nft_sale_with_transfers,
        )),
        Box::new(SingleMotifRule::new(
            "nft_sale",
            MotifKind::NftSale,
            IntentKind::NftSale,
        )),
        Box::new(SingleMotifRule::new(
            "nft_payment_candidate",
            MotifKind::NftPaymentCandidate,
            IntentKind::NftPurchase,
        )),
    ]
}
