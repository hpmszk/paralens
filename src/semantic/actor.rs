//! Actor resolution: AddressCategory → ActorType. Protocol infrastructure is never an actor.

use super::types::{AddressCategory, ActorType};

/// Maps static category to capability. Returns `None` for protocol infrastructure;
/// those addresses are never treated as economic actors.
pub fn resolve_actor_type(category: AddressCategory) -> Option<ActorType> {
    match category {
        AddressCategory::Exchange | AddressCategory::Custodian => {
            Some(ActorType::CustodialExchange)
        }
        AddressCategory::Treasury => Some(ActorType::TreasuryWallet),
        AddressCategory::Governance => Some(ActorType::DAO),
        AddressCategory::MEVBot | AddressCategory::KnownBot => Some(ActorType::AutomatedBot),
        AddressCategory::SmartWallet => Some(ActorType::SmartWalletActor),
        AddressCategory::Unknown => Some(ActorType::UnknownActor),
        // Default for unlabeled: treat as EOA for aggregation; Layer 7 can refine.
        AddressCategory::DexPool
        | AddressCategory::LendingProtocol
        | AddressCategory::BridgeContract
        | AddressCategory::StakingContract
        | AddressCategory::TokenContract
        | AddressCategory::Infrastructure
        | AddressCategory::Multisig => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_infra_not_actor() {
        assert_eq!(resolve_actor_type(AddressCategory::DexPool), None);
        assert_eq!(resolve_actor_type(AddressCategory::TokenContract), None);
        assert_eq!(resolve_actor_type(AddressCategory::BridgeContract), None);
    }

    #[test]
    fn exchange_is_actor() {
        assert_eq!(
            resolve_actor_type(AddressCategory::Exchange),
            Some(ActorType::CustodialExchange)
        );
    }
}
