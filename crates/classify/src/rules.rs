//! `classify.rules`: exact rules over runtime bytecode.

use paralens_bytecode::proxy::Eip1967Slot;
use paralens_bytecode::{analyze, Analysis, Interface, Proxy};
use paralens_findings::{Basis, Evidence, Family, Finding, Producer, Subject};

/// Job name written into every finding this module produces.
pub const JOB: &str = "classify.rules";

/// Version of the rules. Bump it whenever any rule's output could change, and
/// re-bless the evaluation baseline in the same pull request.
pub const VERSION: &str = "0.1.0";

#[must_use]
pub fn producer() -> Producer {
    Producer {
        job: JOB.into(),
        version: VERSION.into(),
    }
}

/// Classify one contract's runtime code, read at `as_of_block`.
///
/// Returns `None` when no rule applies (and for empty code: an address with no
/// code is not a contract at that block).
#[must_use]
pub fn classify(subject: Subject, code: &[u8], as_of_block: u64) -> Option<Finding> {
    if code.is_empty() {
        return None;
    }
    let analysis = analyze(code);
    let (family, detail) = decide(&analysis)?;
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

/// The rule table. Order matters: a proxy dispatches nothing itself, so proxy
/// rules come before interface rules.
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
        Some(Proxy::Eip1967 { slot }) => {
            let which = match slot {
                Eip1967Slot::Implementation => "implementation",
                Eip1967Slot::Beacon => "beacon",
            };
            return Some((
                Family::UpgradeableProxy,
                format!(
                    "runtime code reads the EIP-1967 {which} slot ({}) and uses DELEGATECALL",
                    slot.slot()
                ),
            ));
        }
        None => {}
    }
    let has = |i: Interface| analysis.interfaces.contains(&i);
    if has(Interface::Erc721) {
        return Some((
            Family::Erc721Collection,
            interface_detail(Interface::Erc721),
        ));
    }
    if has(Interface::Erc20) {
        return Some((Family::Erc20Token, interface_detail(Interface::Erc20)));
    }
    None
}

fn interface_detail(interface: Interface) -> String {
    let selectors: Vec<String> = interface
        .selectors()
        .iter()
        .map(ToString::to_string)
        .collect();
    format!(
        "dispatcher compares call data against every {} selector: {}",
        match interface {
            Interface::Erc20 => "ERC-20",
            Interface::Erc721 => "ERC-721",
        },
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

    fn dispatcher(interface: Interface) -> Vec<u8> {
        let mut code = vec![PUSH1, 0x00, 0x35, PUSH1, 0xe0, 0x1c];
        for sel in interface.selectors() {
            code.push(DUP1);
            code.push(PUSH4);
            code.extend(sel.0);
            code.extend([EQ, PUSH1, 0x10, JUMPI]);
        }
        code.push(0x00);
        code
    }

    #[test]
    fn a_complete_erc20_dispatcher_is_a_token() {
        let finding = classify(subject(), &dispatcher(Interface::Erc20), 100).unwrap();
        assert_eq!(finding.family(), Family::Erc20Token);
        assert_eq!(finding.basis(), Basis::Observed);
        assert_eq!(finding.producer(), &producer());
        assert_eq!(finding.as_of_block(), 100);
    }

    #[test]
    fn erc721_wins_over_shared_selectors() {
        let finding = classify(subject(), &dispatcher(Interface::Erc721), 1).unwrap();
        assert_eq!(finding.family(), Family::Erc721Collection);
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
    }
}
