//! Token safety guards and classification scaffold.
//!
//! NOTE: This is a SCHEMA-ONLY scaffold for Phase 2.
//! Existing behavior must remain unchanged; do not wire new types
//! into production logic until feature-gated in later steps.

use super::constants;
use alloy_primitives::Address;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Coarse safety verdict for pricing via DEX pools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenSafetyVerdict {
    /// Canonical well-known token — highest trust.
    Whitelisted,
    /// Unknown but standard ERC20 — price if liquidity exists.
    Unknown,
    /// Known problematic token — do not price.
    Blacklisted,
}

/// High-level token class for semantic and PnL enrichment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenClass {
    Stablecoin,
    Lst,
    Wrapped,
    Governance,
    Standard,
    Unknown,
}

/// Tokens known to be non-standard or dangerous.
static BLACKLIST: LazyLock<HashSet<Address>> = LazyLock::new(|| {
    // Placeholder — populate as honeypots / rebasing edge cases are identified.
    HashSet::new()
});

/// Check an ERC20 address against safety lists.
pub fn check_token(addr: Address) -> TokenSafetyVerdict {
    if constants::KNOWN_DECIMALS.contains_key(&addr) || constants::STABLECOINS.contains(&addr) {
        return TokenSafetyVerdict::Whitelisted;
    }
    if BLACKLIST.contains(&addr) {
        return TokenSafetyVerdict::Blacklisted;
    }
    TokenSafetyVerdict::Unknown
}

/// Returns `true` when the `FlowState.conservation_warnings` contain a warning
/// referencing this token address, which may indicate fee-on-transfer behaviour.
pub fn may_be_fee_on_transfer(conservation_warnings: &[String], token: Address) -> bool {
    let needle = format!("{:?}", token);
    conservation_warnings.iter().any(|w| w.contains(&needle))
}

/// Validates that a `decimals()` return value is reasonable (0..=77).
pub fn validate_decimals(raw: u8) -> bool {
    raw <= 77
}

/// Returns `true` when A and B form a peg pair: both stablecoins (USD-pegged) or both LSTs (ETH-pegged).
/// Used for future PegArbitrage variant and stable/LST peg detection.
pub fn is_peg_pair(a: Address, b: Address) -> bool {
    (constants::STABLECOINS.contains(&a) && constants::STABLECOINS.contains(&b))
        || (constants::LST_ETH.contains(&a) && constants::LST_ETH.contains(&b))
}

/// Classify a token into a high-level TokenClass using only static metadata.
pub fn classify_token(addr: Address) -> TokenClass {
    if constants::STABLECOINS.contains(&addr) {
        return TokenClass::Stablecoin;
    }
    if constants::LST_ETH.contains(&addr) {
        return TokenClass::Lst;
    }
    if constants::WRAPPED_PARITY.contains_key(&addr) {
        return TokenClass::Wrapped;
    }
    if constants::KNOWN_DECIMALS.contains_key(&addr) {
        return TokenClass::Standard;
    }
    TokenClass::Unknown
}


