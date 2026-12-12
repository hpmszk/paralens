//! Standard interfaces recognised from dispatcher selectors.
//!
//! Interfaces are defined by their canonical signatures, and selectors are
//! computed from them, so there is no table of magic numbers to get wrong.

use serde::{Deserialize, Serialize};

use crate::selectors::Selector;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interface {
    Erc20,
    Erc721,
}

impl Interface {
    pub const ALL: [Interface; 2] = [Interface::Erc20, Interface::Erc721];

    /// The functions a contract must dispatch to implement this interface.
    #[must_use]
    pub fn signatures(self) -> &'static [&'static str] {
        match self {
            Interface::Erc20 => &[
                "totalSupply()",
                "balanceOf(address)",
                "transfer(address,uint256)",
                "transferFrom(address,address,uint256)",
                "approve(address,uint256)",
                "allowance(address,address)",
            ],
            Interface::Erc721 => &[
                "balanceOf(address)",
                "ownerOf(uint256)",
                "safeTransferFrom(address,address,uint256)",
                "safeTransferFrom(address,address,uint256,bytes)",
                "transferFrom(address,address,uint256)",
                "approve(address,uint256)",
                "setApprovalForAll(address,bool)",
                "getApproved(uint256)",
                "isApprovedForAll(address,address)",
            ],
        }
    }

    #[must_use]
    pub fn selectors(self) -> Vec<Selector> {
        self.signatures().iter().map(|s| Selector::of(s)).collect()
    }

    /// Every required selector appears in `found`.
    #[must_use]
    pub fn is_implemented_by(self, found: &[Selector]) -> bool {
        self.selectors().iter().all(|s| found.contains(s))
    }
}

/// Interfaces fully present in `found`.
///
/// ERC-721 also dispatches `approve`, `transferFrom` and `balanceOf`, so a
/// complete ERC-721 is not reported as ERC-20 unless it also has
/// `totalSupply` and `allowance`, which ERC-721 does not define.
#[must_use]
pub fn implemented(found: &[Selector]) -> Vec<Interface> {
    Interface::ALL
        .into_iter()
        .filter(|i| i.is_implemented_by(found))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erc20_needs_every_function() {
        let all = Interface::Erc20.selectors();
        assert_eq!(implemented(&all), vec![Interface::Erc20]);
        assert!(implemented(&all[1..]).is_empty());
    }

    #[test]
    fn erc721_is_not_mistaken_for_erc20() {
        let nft = Interface::Erc721.selectors();
        assert_eq!(implemented(&nft), vec![Interface::Erc721]);
    }

    #[test]
    fn known_selectors_match_published_values() {
        // Spot-check against the values every explorer and 4byte list.
        let erc20: Vec<String> = Interface::Erc20
            .selectors()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(erc20.contains(&"0x18160ddd".to_string())); // totalSupply()
        assert!(erc20.contains(&"0x70a08231".to_string())); // balanceOf(address)
        assert!(erc20.contains(&"0x095ea7b3".to_string())); // approve(address,uint256)
    }
}
