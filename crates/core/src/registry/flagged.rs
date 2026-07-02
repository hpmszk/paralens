//! Curated set of publicly flagged / attributed addresses (exploiters, drainers,
//! sanctioned entities) used to enrich wallet classification.
//!
//! This is intentionally separate from the contract-semantic registry
//! (`ethereum_v1.yaml` / `resolver.rs`), which describes protocol contracts and never
//! carries reputational labels. Entries here come from public attribution sources
//! (Etherscan name tags, Blockaid, community trackers) and are used only to *raise*
//! confidence in an exploit/drainer archetype — never to gate structural classification.
//!
//! Address keys MUST be lowercase, 0x-prefixed.

/// Category of a flagged address. Kept small and additive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlaggedCategory {
    /// Exploit proceeds / drainer / hacker funds-movement wallet.
    ExploitDrainer,
}

impl FlaggedCategory {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            FlaggedCategory::ExploitDrainer => "Exploit / Drainer",
        }
    }
}

/// A public attribution for an address.
#[derive(Debug, Clone, Copy)]
pub struct FlaggedTag {
    /// Human-facing label, e.g. "JaredFromSubway Exploiter 1".
    pub label: &'static str,
    /// Coarse category.
    pub category: FlaggedCategory,
    /// Where the attribution comes from, e.g. "Etherscan name tag · Blockaid".
    pub source: &'static str,
}

/// Curated flagged addresses. Lowercase keys.
///
/// JaredFromSubway exploiter cluster — the EOA(s) that drained the
/// `jaredfromsubway.eth` MEV bot and consolidated proceeds across sibling wallets.
/// Only addresses with a full, confirmed hex value from public sources are listed;
/// additional sibling addresses can be appended as they are confirmed.
const FLAGGED: &[(&str, FlaggedTag)] = &[
    (
        "0x3e37f4a10d771ba9de44b6d301410b1bedea65d0",
        FlaggedTag {
            label: "JaredFromSubway Exploiter 1",
            category: FlaggedCategory::ExploitDrainer,
            source: "Etherscan name tag · Blockaid (Exploit/Phish/Hack)",
        },
    ),
    (
        "0x5af38735b215b00aa7c9f93fed7ee415cecb36e1",
        FlaggedTag {
            label: "JaredFromSubway Exploiter (funded sibling)",
            category: FlaggedCategory::ExploitDrainer,
            source: "Etherscan name tag (funded by Exploiter 1)",
        },
    ),
];

/// Return the public attribution for an address, if it is flagged.
///
/// Accepts any case / optional `0x` prefix; matching is case-insensitive.
#[must_use]
pub fn flagged_label(addr: &str) -> Option<FlaggedTag> {
    let norm = normalize(addr);
    FLAGGED
        .iter()
        .find(|(key, _)| *key == norm)
        .map(|(_, tag)| *tag)
}

/// Is this address publicly flagged?
#[must_use]
pub fn is_flagged(addr: &str) -> bool {
    flagged_label(addr).is_some()
}

fn normalize(addr: &str) -> String {
    let t = addr.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    format!("0x{}", t.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_case_insensitively_with_and_without_prefix() {
        // Checksummed
        assert!(is_flagged("0x3e37f4A10d771Ba9dE44b6d301410b1BEdeA65d0"));
        // Lowercase
        assert!(is_flagged("0x3e37f4a10d771ba9de44b6d301410b1bedea65d0"));
        // No prefix
        assert!(is_flagged("3e37f4A10d771Ba9dE44b6d301410b1BEdeA65d0"));
        let tag = flagged_label("0x3e37f4A10d771Ba9dE44b6d301410b1BEdeA65d0").unwrap();
        assert_eq!(tag.label, "JaredFromSubway Exploiter 1");
        assert_eq!(tag.category, FlaggedCategory::ExploitDrainer);
    }

    #[test]
    fn unflagged_returns_none() {
        assert!(flagged_label("0x0000000000000000000000000000000000000000").is_none());
    }
}
