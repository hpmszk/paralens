//! Protocol Intelligence Layer — lightweight protocol-aware enrichment for semantic classification.
//!
//! Three subsystems:
//! 1. Address classification (role-based: router, lending pool, vault, etc.)
//! 2. Function signature detection (liquidation, borrow, repay, swap selectors)
//! 3. Receipt token detection (stETH, cTokens, LP tokens)
//!
//! This module is purely additive — it never replaces structural inference,
//! only provides high-confidence overrides when protocol-level evidence exists.

mod address_roles;
#[allow(dead_code)]
mod function_selectors;
mod receipt_tokens;
mod overrides;

#[cfg(test)]
mod tests;

pub use address_roles::{AddressRole, classify_address, AddressRoleRegistry};
pub use function_selectors::{ProtocolAction, detect_protocol_action, detect_protocol_action_from_logs};
pub use receipt_tokens::{is_receipt_token, ReceiptTokenRegistry};
pub use overrides::apply_overrides;

use alloy_primitives::Address;

use crate::engine::{AssetId, FlowState};

/// Aggregated protocol intelligence for a single transaction.
#[derive(Clone, Debug, Default)]
pub struct ProtocolIntelligence {
    /// Detected protocol action from function selector / log analysis.
    pub action: Option<ProtocolAction>,
    /// Roles of addresses involved in the transaction.
    pub address_roles: Vec<(Address, AddressRole)>,
    /// Whether any receipt tokens were detected in the flow.
    pub has_receipt_tokens: bool,
    /// Receipt token addresses found.
    pub receipt_token_addresses: Vec<Address>,
}

impl ProtocolIntelligence {
    /// Build protocol intelligence from flow state and pre-extracted tx-level action.
    pub fn build(flow: &FlowState, tx_action: Option<ProtocolAction>) -> Self {
        let mut address_roles = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for ((addr, _), _) in &flow.per_address_asset {
            if *addr != Address::ZERO && seen.insert(*addr) {
                let role = classify_address(addr);
                if role != AddressRole::Unknown {
                    address_roles.push((*addr, role));
                }
            }
        }

        let mut receipt_token_addresses = Vec::new();
        let mut has_receipt_tokens = false;
        for ((_, asset), _) in &flow.per_address_asset {
            if let AssetId::Erc20(addr) = asset {
                if is_receipt_token(addr) && !receipt_token_addresses.contains(addr) {
                    receipt_token_addresses.push(*addr);
                    has_receipt_tokens = true;
                }
            }
        }

        Self {
            action: tx_action,
            address_roles,
            has_receipt_tokens,
            receipt_token_addresses,
        }
    }

    pub fn has_router(&self) -> bool {
        self.address_roles.iter().any(|(_, r)| *r == AddressRole::Router)
    }

    /// True when at least one known role is Router and all known roles are Router.
    pub fn has_only_router_roles(&self) -> bool {
        self.has_router()
            && self
                .address_roles
                .iter()
                .all(|(_, role)| *role == AddressRole::Router)
    }

    pub fn router_addresses(&self) -> Vec<Address> {
        self.address_roles
            .iter()
            .filter(|(_, r)| *r == AddressRole::Router)
            .map(|(a, _)| *a)
            .collect()
    }

    pub fn is_liquidation(&self) -> bool {
        matches!(self.action, Some(ProtocolAction::Liquidation))
    }
}
