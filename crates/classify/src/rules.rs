//! `classify.rules`: exact structural rules over runtime bytecode.
//!
//! Every rule names a family only when the cited bytes prove the structure:
//! a proxy template or slot, or a dispatcher that compares against every
//! selector of an interface. Rules are tried in order, most specific first,
//! because interfaces overlap: a Uniswap V2 pair is also an ERC-20 LP token,
//! and a Compound market is also an ERC-20.

use paralens_bytecode::{analyze, Analysis, Interface, Proxy};
use paralens_findings::{Basis, Evidence, Family, Finding, Producer, Subject};

/// Job name written into every finding this module produces.
pub const JOB: &str = "classify.rules";

/// Version of the rules. Bump it whenever any rule's output could change, and
/// re-bless the evaluation baseline in the same pull request.
pub const VERSION: &str = "0.3.0";

#[must_use]
pub fn producer() -> Producer {
    Producer {
        job: JOB.into(),
        version: VERSION.into(),
    }
}

/// Interface rules, most specific first. The first interface the contract
/// fully implements decides its family.
const INTERFACE_RULES: &[(Interface, Family)] = &[
    (Interface::Safe, Family::SmartWallet),
    (Interface::TornadoPool, Family::ZkPrivacyPool),
    (Interface::UniswapV3Pool, Family::DexPool),
    (Interface::UniswapV2Pair, Family::DexPool),
    (Interface::UniswapV2Router, Family::DexRouter),
    (Interface::UniswapV3Router, Family::DexRouter),
    (Interface::AaveV3Pool, Family::LendingMarket),
    (Interface::CompoundMarket, Family::LendingMarket),
    (Interface::Erc1155, Family::Erc1155Collection),
    (Interface::Erc721, Family::Erc721Collection),
    (Interface::Erc20, Family::Erc20Token),
];

/// Classify one contract's runtime code, read at `as_of_block`.
///
/// Returns `None` when no rule applies (and for empty code: an address with no
/// code is not a contract at that block).
#[must_use]
pub fn classify(subject: Subject, code: &[u8], as_of_block: u64) -> Option<Finding> {
    if code.is_empty() {
        return None;
    }
    classify_analysis(subject, &analyze(code), as_of_block)
}

/// Classify from an existing analysis (the job runner analyses each code hash once).
#[must_use]
pub fn classify_analysis(
    subject: Subject,
    analysis: &Analysis,
    as_of_block: u64,
) -> Option<Finding> {
    let (family, detail) = decide(analysis)?;
    let evidence = vec![Evidence::Bytecode {
        code_hash: analysis.code_hash,
        detail,
    }];
    Some(
        Finding::new(
            subject,
            family,
            Basis::Observed,
            evidence,
            producer(),
            as_of_block,
        )
        .expect("rules always cite bytecode evidence with a detail"),
    )
}

fn decide(analysis: &Analysis) -> Option<(Family, String)> {
    match analysis.proxy {
        Some(Proxy::Eip1167 { implementation }) => {
            return Some((
                Family::MinimalProxy,
                format!(
                    "runtime code is the EIP-1167 minimal proxy template, delegating every call to {implementation}"
                ),
            ));
        }
        Some(Proxy::CompactClone { implementation }) => {
            return Some((
                Family::MinimalProxy,
                format!(
                    "runtime code is a 44-byte forwarding proxy: it copies the calldata, DELEGATECALLs {implementation} with all gas, and returns or reverts with its data"
                ),
            ));
        }
        Some(Proxy::Safe) => {
            return Some((
                Family::SmartWallet,
                "runtime code is a Safe proxy: it answers masterCopy() from storage slot 0 and delegates every other call".into(),
            ));
        }
        Some(Proxy::StorageSlot { slot }) => {
            return Some((
                Family::UpgradeableProxy,
                format!(
                    "runtime code reads the {} ({}) and uses DELEGATECALL",
                    slot.description(),
                    slot.slot()
                ),
            ));
        }
        None => {}
    }
    INTERFACE_RULES
        .iter()
        .find(|(interface, _)| analysis.interfaces.contains(interface))
        .map(|(interface, family)| (*family, interface_detail(*interface)))
}

fn interface_detail(interface: Interface) -> String {
    let selectors: Vec<String> = interface
        .selectors()
        .iter()
        .map(ToString::to_string)
        .collect();
    format!(
        "dispatcher compares call data against every {} selector: {}",
        interface.display_name(),
        selectors.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::address;

    const PUSH1: u8 = 0x60;
    const PUSH4: u8 = 0x63;
    const DUP1: u8 = 0x80;
    const EQ: u8 = 0x14;
    const JUMPI: u8 = 0x57;

    fn subject() -> Subject {
        Subject {
            chain_id: 1,
            address: address!("00000000000000000000000000000000000000cc"),
        }
    }

    fn dispatcher(interfaces: &[Interface]) -> Vec<u8> {
        let mut code = vec![PUSH1, 0x00, 0x35, PUSH1, 0xe0, 0x1c];
        for interface in interfaces {
            for sel in interface.selectors() {
                code.push(DUP1);
                code.push(PUSH4);
                code.extend(sel.0);
                code.extend([EQ, PUSH1, 0x10, JUMPI]);
            }
        }
        code.push(0x00);
        code
    }

    fn family_of(interfaces: &[Interface]) -> Option<Family> {
        classify(subject(), &dispatcher(interfaces), 1).map(|f| f.family())
    }

    #[test]
    fn a_complete_erc20_dispatcher_is_a_token() {
        let finding = classify(subject(), &dispatcher(&[Interface::Erc20]), 100).unwrap();
        assert_eq!(finding.family(), Family::Erc20Token);
        assert_eq!(finding.basis(), Basis::Observed);
        assert_eq!(finding.producer(), &producer());
        assert_eq!(finding.as_of_block(), 100);
    }

    #[test]
    fn specific_families_win_over_token_interfaces() {
        // An LP token: ERC-20 plus the pair functions.
        assert_eq!(
            family_of(&[Interface::Erc20, Interface::UniswapV2Pair]),
            Some(Family::DexPool)
        );
        // A cToken is an ERC-20 too.
        assert_eq!(
            family_of(&[Interface::Erc20, Interface::CompoundMarket]),
            Some(Family::LendingMarket)
        );
        assert_eq!(
            family_of(&[Interface::Erc721]),
            Some(Family::Erc721Collection)
        );
        assert_eq!(
            family_of(&[Interface::TornadoPool]),
            Some(Family::ZkPrivacyPool)
        );
    }

    #[test]
    fn a_minimal_proxy_names_its_implementation() {
        let code = paralens_bytecode::parse_hex(
            "363d3d373d3d3d363d73bebebebebebebebebebebebebebebebebebebebe5af43d82803e903d91602b57fd5bf3",
        )
        .unwrap();
        let finding = classify(subject(), &code, 1).unwrap();
        assert_eq!(finding.family(), Family::MinimalProxy);
        let Evidence::Bytecode { detail, .. } = &finding.evidence()[0] else {
            panic!("rules cite bytecode");
        };
        assert!(
            detail.contains("0xBEbeBeBEbeBebeBeBEBEbebEBeBeBebeBeBebebe"),
            "{detail}"
        );
    }

    #[test]
    fn abstains_without_a_rule_and_on_empty_code() {
        assert_eq!(classify(subject(), &[0x60, 0x00, 0x00], 1), None);
        assert_eq!(classify(subject(), &[], 1), None);
        // A partial interface is not enough.
        let partial = Interface::UniswapV2Pair.selectors()[..4].to_vec();
        let mut code = vec![];
        for sel in partial {
            code.push(PUSH4);
            code.extend(sel.0);
            code.push(EQ);
        }
        assert_eq!(classify(subject(), &code, 1), None);
    }
}
