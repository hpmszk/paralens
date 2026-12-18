//! Registry-backed [`TokenClass`] — classifies a drifting token using the real
//! protocol-semantics registry, so a mismatch is attributed to the concrete edge
//! case it implies (rebasing / fee-on-transfer / unmodeled receipt or LP).

use alloy_primitives::Address;

use paralens_txn::reconstruction::AssetId;
use paralens_txn::registry::{AssetRelationKind, RegistryResolver};

use super::drift::TokenClass;

/// Looks up a token's registry asset-relations at a fixed block (relations are
/// block-scoped, so the reconciliation block is captured at construction).
pub struct RegistryTokenClass<'a> {
    resolver: &'a dyn RegistryResolver,
    chain_id: u64,
    block: u64,
}

impl<'a> RegistryTokenClass<'a> {
    #[must_use]
    pub fn new(resolver: &'a dyn RegistryResolver, chain_id: u64, block: u64) -> Self {
        Self {
            resolver,
            chain_id,
            block,
        }
    }

    fn kinds(&self, token: Address) -> Vec<AssetRelationKind> {
        self.resolver
            .resolve_asset(self.chain_id, AssetId::Erc20(token), self.block)
            .iter()
            .filter_map(|reference| self.resolver.asset_relation_kind(reference))
            .collect()
    }
}

impl TokenClass for RegistryTokenClass<'_> {
    fn is_rebasing(&self, token: Address) -> bool {
        self.kinds(token)
            .iter()
            .any(|k| matches!(k, AssetRelationKind::RebasingToken))
    }

    fn is_fee_on_transfer(&self, token: Address) -> bool {
        self.kinds(token)
            .iter()
            .any(|k| matches!(k, AssetRelationKind::FeeOnTransferToken))
    }

    fn is_receipt_or_lp(&self, token: Address) -> bool {
        self.kinds(token).iter().any(|k| {
            matches!(
                k,
                AssetRelationKind::CollateralReceipt
                    | AssetRelationKind::LpShare { .. }
                    | AssetRelationKind::StakedDerivative
                    | AssetRelationKind::Erc4626Share
                    | AssetRelationKind::DebtToken
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paralens_txn::registry::RegistryResolverImpl;
    use std::str::FromStr;

    fn registry() -> RegistryResolverImpl {
        paralens_txn::registry::load_embedded_ethereum_registry().expect("load registry")
    }

    #[test]
    fn steth_is_rebasing_after_deploy() {
        let reg = registry();
        // stETH, marked RebasingToken from block 11473216.
        let steth = Address::from_str("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84").unwrap();
        let class = RegistryTokenClass::new(&reg, 1, 20_000_000);
        assert!(class.is_rebasing(steth), "stETH must classify as rebasing");
        assert!(!class.is_receipt_or_lp(steth));
    }

    #[test]
    fn rebase_relation_not_yet_valid_before_block() {
        let reg = registry();
        let steth = Address::from_str("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84").unwrap();
        // Before valid_from_block (11473216) the relation should not apply.
        let class = RegistryTokenClass::new(&reg, 1, 10_000_000);
        assert!(!class.is_rebasing(steth));
    }

    #[test]
    fn unknown_token_has_no_class() {
        let reg = registry();
        let random = Address::from([0x9a; 20]);
        let class = RegistryTokenClass::new(&reg, 1, 20_000_000);
        assert!(!class.is_rebasing(random));
        assert!(!class.is_fee_on_transfer(random));
        assert!(!class.is_receipt_or_lp(random));
    }
}
