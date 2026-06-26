//! Default ordered L5 rule registry.

use std::sync::OnceLock;

use crate::l1_evidence::Evidence;
use crate::l3_structure::AttributionContext;
use crate::l4_meaning::L4Meaning;
use crate::l4_meaning::MotifKind;

use super::ctx::GrammarCtx;
use super::grammar;
use super::intent::IntentKind;
use super::rule::{arbitrage_fragments, LegacyRule, RuleSet, RuleSetBuilder, SingleMotifRule};
use super::rules;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L5RuleExplanation {
    pub name: &'static str,
    pub version: u32,
    pub matched: bool,
}

pub(crate) fn default_rule_set() -> RuleSet {
    RuleSetBuilder::new()
        .extend(rules::control::early_rules())
        // A DEX limit/intent order placement (CoW EthFlow) escrows an asset; it
        // must outrank `simple_transfer` so the escrow outflow is not read as a
        // plain transfer. No-op unless a `DexLimitOrderPlacement` motif is present.
        .rule(LegacyRule::new(
            "dex_limit_order_placement",
            grammar::rule_dex_limit_order_placement,
        ))
        // An NFT acquisition (the EOA received an ERC-721/1155 against a payment)
        // outranks the generic swap/transfer/batch rules so it is not understated.
        // Gated on the NFT signal + absence of a recognized protocol position, so it
        // only fires for otherwise-weakly-labeled NFT buys/mints.
        .rule(LegacyRule::new(
            "nft_acquisition",
            grammar::rule_nft_acquisition,
        ))
        .rule(LegacyRule::new(
            "simple_transfer",
            grammar::rule_simple_transfer,
        ))
        .rule(LegacyRule::new(
            "swap_with_transfers",
            grammar::rule_swap_with_transfers,
        ))
        .rule(LegacyRule::new("swap", grammar::rule_swap))
        .rule(LegacyRule::new("mev_bundle", grammar::rule_mev_bundle))
        .rule(LegacyRule::new(
            "liquidation_arbitrage",
            grammar::rule_liquidation_arbitrage,
        ))
        .rule(LegacyRule::with_fragments(
            "arbitrage_from_convergence_or_cycle",
            grammar::rule_arbitrage_from_convergence_or_cycle,
            arbitrage_fragments,
        ))
        .rule(LegacyRule::with_fragments(
            "arbitrage_from_cycle_and_route",
            grammar::rule_arbitrage_from_cycle_and_route,
            arbitrage_fragments,
        ))
        .rule(LegacyRule::with_fragments(
            "arbitrage",
            grammar::rule_arbitrage,
            arbitrage_fragments,
        ))
        .rule(LegacyRule::new(
            "operating_contract_profit_arbitrage",
            grammar::rule_operating_contract_profit_arbitrage,
        ))
        // Liquidity provision/removal is the deliberate action of the actor; an
        // accompanying ratio/proceeds swap is instrumental. These rules are
        // no-ops without an actor liquidity motif, so ranking them ahead of the
        // generic swap-aggregation rules only affects LP transactions (it stops
        // a dominant mint/burn being mislabeled `AggregatedSwap`).
        .rule(LegacyRule::new(
            "liquidity_provision_with_transfers",
            grammar::rule_liquidity_provision_with_transfers,
        ))
        .rule(LegacyRule::new(
            "liquidity_removal_with_transfers",
            grammar::rule_liquidity_removal_with_transfers,
        ))
        .rule(LegacyRule::new(
            "liquidity_removal_with_exchange",
            grammar::rule_liquidity_removal_with_exchange,
        ))
        .rule(LegacyRule::new(
            "exchange_route",
            grammar::rule_exchange_route,
        ))
        .rule(LegacyRule::new(
            "structural_exchange_only",
            grammar::rule_structural_exchange_only,
        ))
        .rule(LegacyRule::new(
            "aggregated_swap_with_transfers",
            grammar::rule_aggregated_swap_with_transfers,
        ))
        .rule(LegacyRule::new(
            "aggregated_swap_or_arbitrage",
            grammar::rule_aggregated_swap_or_arbitrage,
        ))
        .rule(LegacyRule::new(
            "aggregated_swap",
            grammar::rule_aggregated_swap,
        ))
        .rule(LegacyRule::new(
            "cyclic_exchange",
            grammar::rule_cyclic_exchange,
        ))
        .rule(LegacyRule::new(
            "liquidation_with_swap",
            grammar::rule_liquidation_with_swap,
        ))
        .rule(LegacyRule::new(
            "leveraged_position_open",
            grammar::rule_leveraged_position_open,
        ))
        .rule(LegacyRule::new(
            "leveraged_position_close",
            grammar::rule_leveraged_position_close,
        ))
        .rule(LegacyRule::new(
            "lending_deposit_with_transfers",
            grammar::rule_lending_deposit_with_transfers,
        ))
        .rule(LegacyRule::new(
            "repay_with_transfers",
            grammar::rule_repay_with_transfers,
        ))
        .rule(LegacyRule::new(
            "lending_withdraw_with_transfers",
            grammar::rule_lending_withdraw_with_transfers,
        ))
        .rule(LegacyRule::new(
            "borrow_with_transfers",
            grammar::rule_borrow_with_transfers,
        ))
        .rule(LegacyRule::new(
            "loan_refinanced_with_transfers",
            grammar::rule_loan_refinanced_with_transfers,
        ))
        .rule(LegacyRule::new(
            "nft_sale_with_transfers",
            grammar::rule_nft_sale_with_transfers,
        ))
        .rule(LegacyRule::new(
            "bridge_deposit_with_transfers",
            grammar::rule_bridge_deposit_with_transfers,
        ))
        .rule(SingleMotifRule::new(
            "liquidity_add",
            MotifKind::LiquidityAdd,
            IntentKind::LiquidityProvision,
        ))
        .rule(SingleMotifRule::new(
            "liquidity_remove",
            MotifKind::LiquidityRemove,
            IntentKind::LiquidityRemoval,
        ))
        .rule(SingleMotifRule::new(
            "lending_deposit",
            MotifKind::LendingDeposit,
            IntentKind::LendingDeposit,
        ))
        .rule(SingleMotifRule::new(
            "lending_withdraw",
            MotifKind::LendingWithdraw,
            IntentKind::LendingWithdraw,
        ))
        .rule(SingleMotifRule::new(
            "loan_refinanced",
            MotifKind::LoanRefinanced,
            IntentKind::LoanRefinanced,
        ))
        .rule(SingleMotifRule::new(
            "borrow",
            MotifKind::Borrow,
            IntentKind::Borrow,
        ))
        .rule(SingleMotifRule::new(
            "repay",
            MotifKind::Repay,
            IntentKind::Repay,
        ))
        .rule(SingleMotifRule::new(
            "liquidate",
            MotifKind::Liquidate,
            IntentKind::Liquidation,
        ))
        .rule(SingleMotifRule::new(
            "bridge_deposit_local",
            MotifKind::BridgeDepositLocal,
            IntentKind::BridgeOutLocal,
        ))
        .rule(SingleMotifRule::new(
            "bridge_withdraw_local",
            MotifKind::BridgeWithdrawLocal,
            IntentKind::BridgeInLocal,
        ))
        .rule(SingleMotifRule::new(
            "nft_sale",
            MotifKind::NftSale,
            IntentKind::NftSale,
        ))
        .rule(SingleMotifRule::new(
            "nft_payment_candidate",
            MotifKind::NftPaymentCandidate,
            IntentKind::NftPurchase,
        ))
        .rule(LegacyRule::new(
            "owner_treasury_sweep",
            grammar::rule_owner_treasury_sweep,
        ))
        .rule(LegacyRule::new(
            "native_unwrap_with_transfers",
            grammar::rule_unwrap_with_transfers,
        ))
        .rule(LegacyRule::new(
            "native_unwrap_only",
            grammar::rule_native_unwrap_only,
        ))
        .rule(LegacyRule::new(
            "native_wrap_only",
            grammar::rule_native_wrap_only,
        ))
        .rule(LegacyRule::new(
            "approval_only",
            grammar::rule_approval_only,
        ))
        // Fallback: an operating contract's routed swap that L3 could not assemble
        // into an exchange motif (e.g. a swap through 1:1 wrapper tokens whose
        // mint/burn legs sever lineage). Outranks approval_and_action / batch so the
        // actor's net token-exchange is labeled AggregatedSwap rather than a batch.
        // Gated (operating contract + bilateral net + a registry Swap event), so it
        // only rescues txs that would otherwise degrade to Batch/ApprovalAndAction.
        .rule(LegacyRule::new(
            "operating_contract_aggregated_swap",
            grammar::rule_operating_contract_aggregated_swap,
        ))
        // Sibling fallback for the bare-EOA case: a swap routed through a registered
        // router whose output went to an external recipient (so the payer != the
        // beneficiary, no exchange motif forms). Outranks batch so it is labeled
        // Swap/AggregatedSwap rather than a batch. Gated (infrastructure tx.to + a
        // registry Swap event + shattered all-transfer legs), so a genuine multisend
        // (no swap event / unregistered tx.to) is untouched.
        .rule(LegacyRule::new(
            "infrastructure_routed_swap",
            grammar::rule_infrastructure_routed_swap,
        ))
        .rule(LegacyRule::new(
            "approval_and_action",
            grammar::rule_approval_and_action,
        ))
        .rule(LegacyRule::new(
            "batch_transfer",
            grammar::rule_batch_transfer,
        ))
        .rule(LegacyRule::new("batch", grammar::rule_batch))
        // Late rescue: a lone closed value system that is a pure actor outflow is a
        // disbursement/transfer, not an unresolved complex flow. Ordered after the
        // named-protocol and batch rules so it only catches what would otherwise be
        // `UnknownComplexFlow`.
        .rule(LegacyRule::new(
            "closed_outflow_transfer",
            grammar::rule_closed_outflow_transfer,
        ))
        // Non-value transaction types: a contract deployment (CREATE/CREATE2) or a
        // multi-venue method call that nets only dust. Registered as bottom fallbacks
        // above `non_economic` so they only upgrade what would otherwise be
        // `NonEconomic`/`UnknownComplexFlow` — never overriding a real value intent.
        .rule(LegacyRule::new(
            "contract_deployment",
            grammar::rule_contract_deployment,
        ))
        .rule(LegacyRule::new(
            "contract_interaction",
            grammar::rule_contract_interaction,
        ))
        .rule(LegacyRule::new("non_economic", grammar::rule_non_economic))
        .extend(rules::utility::rules())
        .build()
}

pub(crate) fn get_default_rule_set() -> &'static RuleSet {
    static RULES: OnceLock<RuleSet> = OnceLock::new();
    RULES.get_or_init(default_rule_set)
}

#[must_use]
pub fn default_rule_names() -> Vec<&'static str> {
    get_default_rule_set().rule_names()
}

#[must_use]
pub fn explain_rules(
    l4: &L4Meaning,
    attribution: &AttributionContext,
    _evidence: &Evidence,
    classifier_version: u32,
) -> Vec<L5RuleExplanation> {
    let ctx = GrammarCtx::new(
        &l4.motifs,
        &l4.semantic_scopes,
        attribution,
        classifier_version,
        None,
        false,
        0,
        None,
        false,
        0,
        false,
    );
    get_default_rule_set()
        .explain(&ctx)
        .into_iter()
        .map(|explanation| L5RuleExplanation {
            name: explanation.name,
            version: explanation.version,
            matched: explanation.matched,
        })
        .collect()
}
