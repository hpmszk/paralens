use crate::core::classifier::evidence::Evidence;
use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::{AddressRole, MetadataRegistry};
use crate::core::types::{AssetKind, TransactionContext};
use std::collections::HashSet;

pub struct FlashLoanMatcher;

impl PatternMatcher for FlashLoanMatcher {
    fn id(&self) -> &str {
        "flash_loan"
    }
    fn name(&self) -> &str {
        "Flash Loan"
    }
    fn priority(&self) -> u32 {
        95
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let incoming: HashSet<_> = ctx.incoming().map(|t| &t.asset.id).collect();
        let outgoing: HashSet<_> = ctx.outgoing().map(|t| &t.asset.id).collect();
        let both: Vec<_> = incoming.intersection(&outgoing).collect();
        if both.is_empty() {
            return None;
        }
        for asset_id in both {
            let has_lending = ctx
                .subject_transfers()
                .filter(|t| &t.asset.id == *asset_id)
                .any(|t| {
                    registry.get_role(&t.from) == AddressRole::LendingProtocol
                        || registry.get_role(&t.to) == AddressRole::LendingProtocol
                });
            if !has_lending {
                continue;
            }
            if analysis.is_flash_loan_pattern(&ctx.subject, asset_id, 10) {
                let gross_in = analysis.gross_inflow(&ctx.subject, asset_id);
                let net = analysis.net_flow(&ctx.subject, asset_id);
                let symbol = ctx
                    .subject_transfers()
                    .find(|t| &t.asset.id == *asset_id)
                    .map(|t| t.asset.symbol.as_str())
                    .unwrap_or("UNKNOWN");
                let summary = format!("Flash loaned {} {} (fee: {})", gross_in, symbol, net.abs());
                return Some(
                    Classification::new(self.id(), self.name(), summary)
                        .with_evidence(Evidence::net_flow(ctx.subject, (*asset_id).clone(), net)),
                );
            }
        }
        None
    }
}

pub struct VaultDepositMatcher;

impl PatternMatcher for VaultDepositMatcher {
    fn id(&self) -> &str {
        "vault_deposit"
    }
    fn name(&self) -> &str {
        "Vault Deposit"
    }
    fn priority(&self) -> u32 {
        90
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let outgoing: Vec<_> = ctx.outgoing().filter(|t| t.asset.id.is_fungible()).collect();
        let incoming: Vec<_> = ctx
            .incoming()
            .filter(|t| registry.get_asset_kind(&t.asset.id) == AssetKind::Receipt)
            .collect();
        if outgoing.is_empty() || incoming.len() != 1 {
            return None;
        }
        let receipt = &incoming[0];
        if registry.get_role(&receipt.from) != AddressRole::Vault {
            return None;
        }
        for t in &outgoing {
            if t.to != receipt.from {
                return None;
            }
            let kind = registry.get_asset_kind(&t.asset.id);
            if kind != AssetKind::Fungible && kind != AssetKind::Wrapped {
                return None;
            }
            if t.involves_zero() {
                return None;
            }
        }
        let deposited: Vec<_> = outgoing.iter().map(|t| format!("{} {}", t.amount, t.asset.symbol)).collect();
        let summary = format!(
            "Deposited {} into vault, received {} {}",
            deposited.join(" + "),
            receipt.amount,
            receipt.asset.symbol
        );
        let mut c = Classification::new(self.id(), self.name(), summary);
        c.add_evidence(Evidence::address_role(receipt.from, AddressRole::Vault));
        for t in outgoing.iter().chain(incoming.iter()) {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}

pub struct VaultWithdrawalMatcher;

impl PatternMatcher for VaultWithdrawalMatcher {
    fn id(&self) -> &str {
        "vault_withdrawal"
    }
    fn name(&self) -> &str {
        "Vault Withdrawal"
    }
    fn priority(&self) -> u32 {
        90
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let outgoing: Vec<_> = ctx
            .outgoing()
            .filter(|t| {
                let k = registry.get_asset_kind(&t.asset.id);
                k == AssetKind::Receipt || k == AssetKind::Debt
            })
            .collect();
        let incoming: Vec<_> = ctx.incoming().filter(|t| t.asset.id.is_fungible()).collect();
        if outgoing.len() != 1 || incoming.is_empty() {
            return None;
        }
        let receipt = &outgoing[0];
        if registry.get_role(&receipt.to) != AddressRole::Vault {
            return None;
        }
        for t in &incoming {
            if t.from != receipt.to {
                return None;
            }
            let kind = registry.get_asset_kind(&t.asset.id);
            if kind != AssetKind::Fungible && kind != AssetKind::Wrapped {
                return None;
            }
        }
        let withdrawn: Vec<_> = incoming.iter().map(|t| format!("{} {}", t.amount, t.asset.symbol)).collect();
        let summary = format!(
            "Withdrew {} from vault by burning {} {}",
            withdrawn.join(" + "),
            receipt.amount,
            receipt.asset.symbol
        );
        let mut c = Classification::new(self.id(), self.name(), summary);
        c.add_evidence(Evidence::address_role(receipt.to, AddressRole::Vault));
        for t in outgoing.iter().chain(incoming.iter()) {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}

pub struct LendingRepayMatcher;

impl PatternMatcher for LendingRepayMatcher {
    fn id(&self) -> &str {
        "lending_repay"
    }
    fn name(&self) -> &str {
        "Loan Repayment"
    }
    fn priority(&self) -> u32 {
        90
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let mut protocols = HashSet::new();
        for t in ctx.subject_transfers() {
            if registry.get_role(&t.from) == AddressRole::LendingProtocol {
                protocols.insert(t.from);
            }
            if registry.get_role(&t.to) == AddressRole::LendingProtocol {
                protocols.insert(t.to);
            }
        }
        for protocol in protocols {
            let mut subject_asset_out = 0u32;
            let mut subject_debt_out = 0u32;
            let mut other_debt_to_protocol = false;
            for t in &ctx.transfers {
                if t.to != protocol {
                    continue;
                }
                let kind = registry.get_asset_kind(&t.asset.id);
                if kind != AssetKind::Debt {
                    continue;
                }
                if t.from == ctx.subject {
                    subject_debt_out += 1;
                } else {
                    other_debt_to_protocol = true;
                }
            }
            for t in &ctx.transfers {
                if t.from == ctx.subject && t.to == protocol {
                    let kind = registry.get_asset_kind(&t.asset.id);
                    if kind == AssetKind::Fungible || kind == AssetKind::Wrapped {
                        subject_asset_out += 1;
                    }
                }
            }
            if subject_asset_out > 0 && subject_debt_out >= 1 && !other_debt_to_protocol {
                let summary = "Repaid loan and burned debt token to lending protocol".to_string();
                let mut c = Classification::new(self.id(), self.name(), summary);
                c.add_evidence(Evidence::address_role(protocol, AddressRole::LendingProtocol));
                return Some(c);
            }
        }
        None
    }
}

pub struct LiquidationMatcher;

impl PatternMatcher for LiquidationMatcher {
    fn id(&self) -> &str {
        "liquidation"
    }
    fn name(&self) -> &str {
        "Liquidation"
    }
    fn priority(&self) -> u32 {
        90
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let mut protocols = HashSet::new();
        for t in ctx.subject_transfers() {
            if registry.get_role(&t.to) == AddressRole::LendingProtocol {
                protocols.insert(t.to);
            }
        }
        for protocol in protocols {
            let mut subject_asset_out = 0u32;
            let mut other_debt_burned = false;
            for t in &ctx.transfers {
                if t.to != protocol {
                    continue;
                }
                let kind = registry.get_asset_kind(&t.asset.id);
                if kind == AssetKind::Debt && t.from != ctx.subject {
                    other_debt_burned = true;
                }
            }
            for t in &ctx.transfers {
                if t.from == ctx.subject && t.to == protocol {
                    let kind = registry.get_asset_kind(&t.asset.id);
                    if kind == AssetKind::Fungible || kind == AssetKind::Wrapped {
                        subject_asset_out += 1;
                    }
                }
            }
            if subject_asset_out > 0 && other_debt_burned {
                let summary = "Liquidated position by paying debt for another address".to_string();
                let mut c = Classification::new(self.id(), self.name(), summary);
                c.add_evidence(Evidence::address_role(protocol, AddressRole::LendingProtocol));
                return Some(c);
            }
        }
        None
    }
}
