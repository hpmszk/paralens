//! Interfaces recognised from dispatcher selectors.
//!
//! Each interface is a set of canonical function signatures. Selectors are
//! computed from them, so there is no table of magic numbers to get wrong. A
//! contract implements an interface only when its dispatcher compares against
//! **every** selector in the set. Each set was checked against canonical
//! mainnet deployments (`crates/classify/tests/live_signatures.md`).

use serde::{Deserialize, Serialize};

use crate::selectors::Selector;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interface {
    Erc20,
    Erc721,
    Erc1155,
    /// Uniswap V2 pair and its forks (constant-product pool).
    UniswapV2Pair,
    /// Uniswap V3 pool and its forks (concentrated liquidity).
    UniswapV3Pool,
    /// Uniswap V2 Router02 and its forks.
    UniswapV2Router,
    /// Uniswap V3 SwapRouter and its forks.
    UniswapV3Router,
    /// Tornado Cash-style pool: commitments, nullifiers, proof verifier.
    TornadoPool,
    /// Compound V2-style money market (cToken).
    CompoundMarket,
    /// Aave V3-style lending pool.
    AaveV3Pool,
    /// Safe (Gnosis Safe) wallet logic.
    Safe,
}

impl Interface {
    pub const ALL: [Interface; 11] = [
        Interface::Erc20,
        Interface::Erc721,
        Interface::Erc1155,
        Interface::UniswapV2Pair,
        Interface::UniswapV3Pool,
        Interface::UniswapV2Router,
        Interface::UniswapV3Router,
        Interface::TornadoPool,
        Interface::CompoundMarket,
        Interface::AaveV3Pool,
        Interface::Safe,
    ];

    /// Human-readable name, for explanations.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Interface::Erc20 => "ERC-20",
            Interface::Erc721 => "ERC-721",
            Interface::Erc1155 => "ERC-1155",
            Interface::UniswapV2Pair => "Uniswap V2-style pair",
            Interface::UniswapV3Pool => "Uniswap V3-style pool",
            Interface::UniswapV2Router => "Uniswap V2-style router",
            Interface::UniswapV3Router => "Uniswap V3-style swap router",
            Interface::TornadoPool => "Tornado-style privacy pool",
            Interface::CompoundMarket => "Compound V2-style market",
            Interface::AaveV3Pool => "Aave V3-style pool",
            Interface::Safe => "Safe wallet",
        }
    }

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
            Interface::Erc1155 => &[
                "safeTransferFrom(address,address,uint256,uint256,bytes)",
                "safeBatchTransferFrom(address,address,uint256[],uint256[],bytes)",
                "balanceOf(address,uint256)",
                "balanceOfBatch(address[],uint256[])",
                "setApprovalForAll(address,bool)",
                "isApprovedForAll(address,address)",
            ],
            Interface::UniswapV2Pair => &[
                "getReserves()",
                "token0()",
                "token1()",
                "swap(uint256,uint256,address,bytes)",
                "mint(address)",
                "burn(address)",
                "skim(address)",
                "sync()",
            ],
            Interface::UniswapV3Pool => &[
                "slot0()",
                "token0()",
                "token1()",
                "fee()",
                "liquidity()",
                "swap(address,bool,int256,uint160,bytes)",
                "mint(address,int24,int24,uint128,bytes)",
                "burn(int24,int24,uint128)",
                "collect(address,int24,int24,uint128,uint128)",
            ],
            Interface::UniswapV2Router => &[
                "factory()",
                "WETH()",
                "swapExactTokensForTokens(uint256,uint256,address[],address,uint256)",
                "swapExactETHForTokens(uint256,address[],address,uint256)",
                "addLiquidity(address,address,uint256,uint256,uint256,uint256,address,uint256)",
                "removeLiquidity(address,address,uint256,uint256,uint256,address,uint256)",
            ],
            Interface::UniswapV3Router => &[
                "factory()",
                "WETH9()",
                "exactInputSingle((address,address,uint24,address,uint256,uint256,uint256,uint160))",
                "exactInput((bytes,address,uint256,uint256,uint256))",
                "exactOutputSingle((address,address,uint24,address,uint256,uint256,uint256,uint160))",
            ],
            Interface::TornadoPool => &[
                "deposit(bytes32)",
                "withdraw(bytes,bytes32,bytes32,address,address,uint256,uint256)",
                "isSpent(bytes32)",
                "nullifierHashes(bytes32)",
                "commitments(bytes32)",
                "verifier()",
            ],
            Interface::CompoundMarket => &[
                "mint(uint256)",
                "redeem(uint256)",
                "redeemUnderlying(uint256)",
                "borrow(uint256)",
                "repayBorrow(uint256)",
                "liquidateBorrow(address,uint256,address)",
            ],
            Interface::AaveV3Pool => &[
                "supply(address,uint256,address,uint16)",
                "withdraw(address,uint256,address)",
                "borrow(address,uint256,uint256,uint16,address)",
                "repay(address,uint256,uint256,address)",
                "liquidationCall(address,address,address,uint256,bool)",
            ],
            Interface::Safe => &[
                "execTransaction(address,uint256,bytes,uint8,uint256,uint256,uint256,address,address,bytes)",
                "getOwners()",
                "getThreshold()",
                "nonce()",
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

/// Interfaces fully present in `found`, in [`Interface::ALL`] order.
///
/// Sets overlap (a Uniswap V2 pair is also an ERC-20 LP token; ERC-721 shares
/// `approve` and `transferFrom` with ERC-20), so several may be reported.
/// Choosing the family is the classifier's job, not this function's.
#[must_use]
pub fn implemented(found: &[Selector]) -> Vec<Interface> {
    Interface::ALL
        .into_iter()
        .filter(|i| i.is_implemented_by(found))
        .collect()
}

/// Signature names for selectors this crate knows, for explanations.
#[must_use]
pub fn known_signature(selector: Selector) -> Option<&'static str> {
    Interface::ALL
        .iter()
        .flat_map(|i| i.signatures().iter())
        .chain(EXTRA_SIGNATURES.iter())
        .copied()
        .find(|sig| Selector::of(sig) == selector)
}

/// Common functions outside the interface sets, so explanations can name them.
const EXTRA_SIGNATURES: &[&str] = &[
    "name()",
    "symbol()",
    "decimals()",
    "owner()",
    "transferOwnership(address)",
    "renounceOwnership()",
    "pause()",
    "unpause()",
    "paused()",
    "upgradeTo(address)",
    "upgradeToAndCall(address,bytes)",
    "implementation()",
    "admin()",
    "changeAdmin(address)",
    "multicall(bytes[])",
    "multicall(uint256,bytes[])",
    "deposit()",
    "withdraw(uint256)",
    "permit(address,address,uint256,uint256,uint8,bytes32,bytes32)",
    "nonces(address)",
    "DOMAIN_SEPARATOR()",
    "supportsInterface(bytes4)",
    "tokenURI(uint256)",
    "uri(uint256)",
    "execute(bytes,bytes[],uint256)",
    "execute(bytes,bytes[])",
    "Claim()",
    "claim()",
    "SecurityUpdate()",
    "setTokenURI(uint256,string)",
    "mint(address,uint256)",
    "burn(uint256)",
    "burnFrom(address,uint256)",
    "blacklist(address)",
    "setFee(uint256)",
    "setMaxTxAmount(uint256)",
    "excludeFromFee(address)",
    "openTrading()",
];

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
        assert_eq!(
            Selector::of("getReserves()").to_string(),
            "0x0902f1ac",
            "Uniswap V2 getReserves"
        );
    }

    #[test]
    fn every_interface_has_distinct_selectors() {
        for i in Interface::ALL {
            let mut s = i.selectors();
            s.sort();
            s.dedup();
            assert_eq!(s.len(), i.signatures().len(), "{i:?} repeats a selector");
        }
    }

    #[test]
    fn known_signatures_resolve() {
        assert_eq!(
            known_signature(Selector::of("transfer(address,uint256)")),
            Some("transfer(address,uint256)")
        );
        assert_eq!(known_signature(Selector([0xde, 0xad, 0xbe, 0xef])), None);
    }
}
