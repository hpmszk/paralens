//! `classify.rules`: exact structural rules over runtime bytecode.
//!
//! Every rule names a family only when the cited bytes prove the structure:
//! a proxy template or slot, or a dispatcher that compares against every
//! selector of an interface. Rules are tried in order, most specific first,
//! because interfaces overlap: a Uniswap V2 pair is also an ERC-20 LP token,
//! and a Compound market is also an ERC-20.

use paralens_bytecode::{analyze, Analysis, Interface, Proxy, Selector};
use paralens_findings::{Basis, Capability, Evidence, Family, Finding, Producer, Subject};

/// Job name written into every finding this module produces.
pub const JOB: &str = "classify.rules";

/// Version of the rules. Bump it whenever any rule's output could change, and
/// re-bless the evaluation baseline in the same pull request.
pub const VERSION: &str = "0.5.0";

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
    (Interface::Erc4337AccountV07, Family::SmartWallet),
    (Interface::Erc4337AccountV06, Family::SmartWallet),
    (Interface::Erc4337EntryPointV07, Family::EntryPoint),
    (Interface::ZodiacModule, Family::WalletModule),
    (Interface::TornadoPool, Family::ZkPrivacyPool),
    (Interface::UniswapV3Pool, Family::DexPool),
    (Interface::UniswapV2Pair, Family::DexPool),
    (Interface::UniswapV2Router, Family::DexRouter),
    (Interface::UniswapV3Router, Family::DexRouter),
    (Interface::AaveV3Pool, Family::LendingMarket),
    (Interface::CompoundMarket, Family::LendingMarket),
    (Interface::OzGovernor, Family::Governance),
    (Interface::OzTimelock, Family::Timelock),
    (Interface::CompoundTimelock, Family::Timelock),
    (Interface::ChainlinkFeed, Family::PriceFeed),
    (Interface::ForwarderWallet, Family::DepositForwarder),
    (Interface::CrossChainEscrow, Family::Escrow),
    (Interface::Erc4626, Family::TokenizedVault),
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
///
/// A contract no family rule matches still gets a finding, of family
/// `unknown`, when its code shows capabilities: "we cannot say what this is,
/// but it has an owner who can pause it" is observed and useful.
#[must_use]
pub fn classify_analysis(
    subject: Subject,
    analysis: &Analysis,
    as_of_block: u64,
) -> Option<Finding> {
    let decided = decide(analysis);
    let capabilities = if decided
        .as_ref()
        .is_some_and(|(f, _)| *f == Family::DataStore)
    {
        None
    } else {
        capabilities_of(analysis)
    };
    let mut evidence = Vec::new();
    let family = match decided {
        Some((family, detail)) => {
            evidence.push(Evidence::Bytecode {
                code_hash: analysis.code_hash,
                detail,
            });
            family
        }
        None if capabilities.is_some() => Family::Unknown,
        None => return None,
    };
    build(subject, family, evidence, capabilities, as_of_block)
}

/// One finding from rules evidence, with the capabilities' evidence last.
fn build(
    subject: Subject,
    family: Family,
    mut evidence: Vec<Evidence>,
    capabilities: Option<(Vec<Capability>, Evidence)>,
    as_of_block: u64,
) -> Option<Finding> {
    let mut found = Vec::new();
    if let Some((caps, cited)) = capabilities {
        found = caps;
        evidence.push(cited);
    }
    Some(
        Finding::new(
            subject,
            family,
            Basis::Observed,
            evidence,
            producer(),
            as_of_block,
        )
        .and_then(|f| f.with_capabilities(found))
        .expect("rules always cite bytecode evidence with a detail"),
    )
}

/// Classify a clone through the code it runs.
///
/// A clone (EIP-1167 or the compact forwarder) executes its implementation's
/// code against its own storage, so it has the implementation's family. The
/// finding cites both: the clone's code, which fixes the implementation, and
/// the implementation's code at `as_of_block`, which shows the interface.
/// Falls back to [`classify_analysis`] (a minimal proxy) when `clone` is not a
/// clone of `implementation`, the implementation has no code, is itself a
/// proxy, or matches no rule.
///
/// `created_by` is the address whose CREATE made the clone, when known. A
/// contract that clones itself uses the clones as helpers (XEN batch minters
/// on Ethereum: 30,115 in one day), not as instances of its interface, so
/// such a clone stays a minimal proxy and the finding says who made it.
#[must_use]
pub fn classify_clone(
    subject: Subject,
    clone: &Analysis,
    implementation: &Analysis,
    created_by: Option<alloy_primitives::Address>,
    as_of_block: u64,
) -> Option<Finding> {
    let fallback = || classify_analysis(subject, clone, as_of_block);
    let Some(address) = clone.proxy.and_then(|p| p.fixed_implementation()) else {
        return fallback();
    };
    if created_by == Some(address) {
        let (family, detail) = decide(clone)?;
        return Some(
            Finding::new(
                subject,
                family,
                Basis::Observed,
                vec![Evidence::Bytecode {
                    code_hash: clone.code_hash,
                    detail: format!(
                        "{detail}; {address} created it, so it is a helper that contract made for itself, not an instance of its interface"
                    ),
                }],
                producer(),
                as_of_block,
            )
            .expect("rules always cite bytecode evidence with a detail"),
        );
    }
    if implementation.size == 0
        || implementation.proxy.is_some()
        || implementation.halts_at_entry.is_some()
    {
        return fallback();
    }
    let (_, clone_detail) = decide(clone)?;
    let mut evidence = vec![Evidence::Bytecode {
        code_hash: clone.code_hash,
        detail: clone_detail,
    }];
    let capabilities = capabilities_of(implementation);
    let family = match decide(implementation) {
        Some((family, detail)) => {
            evidence.push(Evidence::Bytecode {
                code_hash: implementation.code_hash,
                detail: format!(
                    "the implementation {address}, whose code every call runs: {detail}"
                ),
            });
            family
        }
        // No family for the implementation: still a minimal proxy, but what
        // the code it runs can do is worth saying.
        None if capabilities.is_some() => Family::MinimalProxy,
        None => return fallback(),
    };
    let capabilities = capabilities.map(|(caps, cited)| {
        let Evidence::Bytecode { code_hash, detail } = cited else {
            unreachable!("capabilities cite bytecode")
        };
        (
            caps,
            Evidence::Bytecode {
                code_hash,
                detail: format!("the implementation {address}: {detail}"),
            },
        )
    });
    build(subject, family, evidence, capabilities, as_of_block)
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
        Some(Proxy::Eip7702Delegation { delegate }) => {
            return Some((
                Family::DelegatedAccount,
                format!(
                    "code is the 23-byte EIP-7702 delegation designator 0xef0100 followed by {delegate}: the account runs that address's code, and its own key can still sign"
                ),
            ));
        }
        Some(Proxy::StorageSlot { slot }) => {
            // An implementation that can upgrade itself (UUPS) also reads the
            // slot and uses DELEGATECALL; a full interface says it is the
            // logic, not a forwarding proxy.
            if let Some(found) = interface_rule(analysis) {
                return Some(found);
            }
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
    if let Some(op) = analysis.halts_at_entry {
        let (name, effect) = if op == 0 {
            ("STOP", "any call does nothing and succeeds")
        } else {
            ("INVALID", "any call fails at once")
        };
        return Some((
            Family::DataStore,
            format!(
                "the first byte is 0x{op:02x} ({name}): {effect}, so the {} bytes are data, not a program",
                analysis.size
            ),
        ));
    }
    interface_rule(analysis)
}

fn interface_rule(analysis: &Analysis) -> Option<(Family, String)> {
    INTERFACE_RULES
        .iter()
        .find(|(interface, _)| analysis.interfaces.contains(interface))
        .map(|(interface, family)| (*family, interface_detail(*interface)))
}

/// Entry points that give a capability: `all` must all be present, or any
/// one of `any`.
struct CapabilityRule {
    capability: Capability,
    all: &'static [&'static str],
    any: &'static [&'static str],
}

const CAPABILITY_RULES: &[CapabilityRule] = &[
    CapabilityRule {
        capability: Capability::HasOwner,
        all: &["owner()", "transferOwnership(address)"],
        any: &[],
    },
    CapabilityRule {
        capability: Capability::RoleAccess,
        all: &["hasRole(bytes32,address)", "grantRole(bytes32,address)"],
        any: &[],
    },
    CapabilityRule {
        capability: Capability::Mint,
        all: &[],
        any: &[
            "mint(address,uint256)",
            "mint(address,uint256,uint256,bytes)",
        ],
    },
    CapabilityRule {
        capability: Capability::Pause,
        all: &[],
        any: &["pause()"],
    },
    CapabilityRule {
        capability: Capability::Blocklist,
        all: &[],
        any: &[
            "blacklist(address)",
            "addBlackList(address)",
            "addToBlacklist(address)",
            "setBlacklist(address,bool)",
            "blacklistAddress(address)",
        ],
    },
    CapabilityRule {
        capability: Capability::Upgrade,
        all: &[],
        any: &["upgradeTo(address)", "upgradeToAndCall(address,bytes)"],
    },
    CapabilityRule {
        capability: Capability::FlashLoan,
        all: &[],
        any: &[
            "flashLoan(address,address,uint256,bytes)",
            "flashLoan(address,address[],uint256[],uint256[],address,bytes,uint16)",
            "flashLoanSimple(address,address,uint256,bytes,uint16)",
            "flashLoan(address,address[],uint256[],bytes)",
            "flash(address,uint256,uint256,bytes)",
        ],
    },
    CapabilityRule {
        capability: Capability::Permit,
        all: &[],
        any: &["permit(address,address,uint256,uint256,uint8,bytes32,bytes32)"],
    },
];

/// What the code can do, and the evidence that says so. `None` when nothing
/// was found. Code that is data has no capabilities.
fn capabilities_of(analysis: &Analysis) -> Option<(Vec<Capability>, Evidence)> {
    if analysis.halts_at_entry.is_some() || analysis.size == 0 {
        return None;
    }
    let has = |sig: &str| analysis.selectors.contains(&Selector::of(sig));
    let mut caps = Vec::new();
    let mut shown = Vec::new();
    for rule in CAPABILITY_RULES {
        let matched: Vec<&str> = if rule.all.is_empty() {
            rule.any.iter().copied().filter(|s| has(s)).collect()
        } else if rule.all.iter().all(|s| has(s)) {
            rule.all.to_vec()
        } else {
            Vec::new()
        };
        if !matched.is_empty() {
            caps.push(rule.capability);
            shown.push(format!("{} ({})", matched.join(" and "), rule.capability));
        }
    }
    let ins = analysis.instructions;
    if ins.create || ins.create2 {
        caps.push(Capability::DeploysContracts);
        let which = match (ins.create, ins.create2) {
            (true, true) => "CREATE and CREATE2 instructions",
            (true, false) => "a CREATE instruction",
            _ => "a CREATE2 instruction",
        };
        shown.push(format!("{which} ({})", Capability::DeploysContracts));
    }
    if ins.selfdestruct {
        caps.push(Capability::SelfDestruct);
        shown.push(format!(
            "a SELFDESTRUCT instruction ({})",
            Capability::SelfDestruct
        ));
    }
    if caps.is_empty() {
        return None;
    }
    Some((
        caps,
        Evidence::Bytecode {
            code_hash: analysis.code_hash,
            detail: format!(
                "the code has {}; these are entry points and instructions in the bytes, and who may use them is not checked",
                shown.join("; ")
            ),
        },
    ))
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

    fn clone_of(implementation: &str) -> Vec<u8> {
        paralens_bytecode::parse_hex(&format!(
            "363d3d373d3d3d363d73{implementation}5af43d82803e903d91602b57fd5bf3"
        ))
        .unwrap()
    }

    #[test]
    fn a_clone_has_its_implementations_family_and_cites_both_codes() {
        let clone = analyze(&clone_of("bebebebebebebebebebebebebebebebebebebebe"));
        let token = analyze(&dispatcher(&[Interface::Erc20]));
        let f = classify_clone(subject(), &clone, &token, None, 7).unwrap();
        assert_eq!(f.family(), Family::Erc20Token);
        assert_eq!(f.basis(), Basis::Observed);
        assert_eq!(f.as_of_block(), 7);
        let hashes: Vec<_> = f
            .evidence()
            .iter()
            .map(|e| match e {
                Evidence::Bytecode { code_hash, .. } => *code_hash,
                Evidence::Transaction { .. } => panic!("rules cite bytecode"),
            })
            .collect();
        assert_eq!(hashes, vec![clone.code_hash, token.code_hash]);
        let Evidence::Bytecode { detail, .. } = &f.evidence()[1] else {
            unreachable!()
        };
        assert!(
            detail.contains("0xBEbeBeBEbeBebeBeBEBEbebEBeBeBebeBeBebebe"),
            "{detail}"
        );
    }

    #[test]
    fn a_clone_its_implementation_made_is_a_helper_not_an_instance() {
        let implementation = alloy_primitives::address!("bebebebebebebebebebebebebebebebebebebebe");
        let clone = analyze(&clone_of("bebebebebebebebebebebebebebebebebebebebe"));
        let nft = analyze(&dispatcher(&[Interface::Erc721]));
        let f = classify_clone(subject(), &clone, &nft, Some(implementation), 1).unwrap();
        assert_eq!(f.family(), Family::MinimalProxy);
        assert_eq!(f.evidence().len(), 1);
        let Evidence::Bytecode { detail, .. } = &f.evidence()[0] else {
            unreachable!()
        };
        assert!(detail.contains("helper"), "{detail}");
        // Made by a separate factory: an instance, with the implementation's family.
        let other = alloy_primitives::address!("f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0");
        let g = classify_clone(subject(), &clone, &nft, Some(other), 1).unwrap();
        assert_eq!(g.family(), Family::Erc721Collection);
    }

    #[test]
    fn a_clone_stays_a_minimal_proxy_when_the_implementation_says_nothing() {
        let clone = analyze(&clone_of("bebebebebebebebebebebebebebebebebebebebe"));
        let minimal = |impl_code: &[u8]| {
            classify_clone(subject(), &clone, &analyze(impl_code), None, 1).map(|f| f.family())
        };
        // No code, no rule, or another proxy: keep what the clone's own code proves.
        assert_eq!(minimal(&[]), Some(Family::MinimalProxy));
        assert_eq!(minimal(&[0x60, 0x00, 0x00]), Some(Family::MinimalProxy));
        assert_eq!(
            minimal(&clone_of("abababababababababababababababababababab")),
            Some(Family::MinimalProxy)
        );
        // Code that is not a clone is classified as itself.
        let token = analyze(&dispatcher(&[Interface::Erc20]));
        let not_clone = analyze(&dispatcher(&[Interface::Erc721]));
        assert_eq!(
            classify_clone(subject(), &not_clone, &token, None, 1).map(|f| f.family()),
            Some(Family::Erc721Collection)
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

    fn with_functions(interfaces: &[Interface], extra: &[&str]) -> Vec<u8> {
        let mut code = dispatcher(interfaces);
        code.pop(); // the trailing STOP
        for sig in extra {
            code.push(DUP1);
            code.push(PUSH4);
            code.extend(Selector::of(sig).0);
            code.extend([EQ, PUSH1, 0x10, JUMPI]);
        }
        code.push(0x00);
        code
    }

    #[test]
    fn new_interfaces_name_their_families() {
        let cases = [
            (Interface::ZodiacModule, Family::WalletModule),
            (Interface::ForwarderWallet, Family::DepositForwarder),
            (Interface::CrossChainEscrow, Family::Escrow),
            (Interface::OzGovernor, Family::Governance),
            (Interface::OzTimelock, Family::Timelock),
            (Interface::CompoundTimelock, Family::Timelock),
            (Interface::ChainlinkFeed, Family::PriceFeed),
            (Interface::Erc4337EntryPointV07, Family::EntryPoint),
            (Interface::Erc4337AccountV06, Family::SmartWallet),
            (Interface::Erc4337AccountV07, Family::SmartWallet),
        ];
        for (interface, family) in cases {
            assert_eq!(family_of(&[interface]), Some(family), "{interface:?}");
        }
        // A vault's shares are an ERC-20; the vault is the answer.
        assert_eq!(
            family_of(&[Interface::Erc20, Interface::Erc4626]),
            Some(Family::TokenizedVault)
        );
    }

    #[test]
    fn code_that_halts_at_its_first_byte_is_data_without_capabilities() {
        // A blob whose bytes happen to contain an owner()/pause() dispatcher.
        let mut blob = vec![0x00];
        blob.extend(with_functions(
            &[],
            &["owner()", "transferOwnership(address)", "pause()"],
        ));
        let f = classify(subject(), &blob, 1).unwrap();
        assert_eq!(f.family(), Family::DataStore);
        assert!(f.capabilities().is_empty());
        let invalid = classify(subject(), &[0xfe, 0x01], 1).unwrap();
        assert_eq!(invalid.family(), Family::DataStore);
    }

    #[test]
    fn an_eip7702_designator_is_a_delegated_account() {
        let mut code = vec![0xef, 0x01, 0x00];
        code.extend([0x77; 20]);
        let f = classify(subject(), &code, 1).unwrap();
        assert_eq!(f.family(), Family::DelegatedAccount);
        let Evidence::Bytecode { detail, .. } = &f.evidence()[0] else {
            unreachable!()
        };
        assert!(
            detail.contains("0x7777777777777777777777777777777777777777"),
            "{detail}"
        );
    }

    #[test]
    fn capabilities_are_reported_with_the_family() {
        let code = with_functions(
            &[Interface::Erc20],
            &[
                "mint(address,uint256)",
                "pause()",
                "owner()",
                "transferOwnership(address)",
            ],
        );
        let f = classify(subject(), &code, 1).unwrap();
        assert_eq!(f.family(), Family::Erc20Token);
        assert_eq!(
            f.capabilities(),
            &[Capability::HasOwner, Capability::Mint, Capability::Pause]
        );
        assert_eq!(f.evidence().len(), 2);
        let Evidence::Bytecode { detail, .. } = &f.evidence()[1] else {
            unreachable!()
        };
        assert!(detail.contains("mint(address,uint256) (mint)"), "{detail}");
        assert!(detail.contains("not checked"), "{detail}");
    }

    #[test]
    fn owner_alone_is_not_enough_for_has_owner() {
        let code = with_functions(&[Interface::Erc20], &["owner()"]);
        assert!(classify(subject(), &code, 1)
            .unwrap()
            .capabilities()
            .is_empty());
    }

    #[test]
    fn unmatched_code_with_capabilities_is_unknown_not_silent() {
        let code = with_functions(&[], &["owner()", "transferOwnership(address)", "pause()"]);
        let f = classify(subject(), &code, 1).unwrap();
        assert_eq!(f.family(), Family::Unknown);
        assert_eq!(f.capabilities(), &[Capability::HasOwner, Capability::Pause]);
        // Instructions count too: PUSH1 0 PUSH1 0 PUSH1 0 CREATE2.
        let factory = classify(subject(), &[0x60, 0, 0x60, 0, 0x60, 0, 0xf5], 1).unwrap();
        assert_eq!(factory.capabilities(), &[Capability::DeploysContracts]);
    }

    #[test]
    fn an_implementation_that_upgrades_itself_is_not_a_proxy() {
        // UUPS logic: reads the EIP-1967 slot and DELEGATECALLs in
        // upgradeToAndCall, and has a full smart-account dispatcher.
        let mut code = with_functions(
            &[Interface::Erc4337AccountV06],
            &["upgradeToAndCall(address,bytes)"],
        );
        code.pop();
        code.push(0x7f);
        code.extend(paralens_bytecode::proxy::EIP1967_IMPLEMENTATION_SLOT.0);
        code.extend([0x54, 0xf4, 0x00]); // SLOAD DELEGATECALL STOP
        let f = classify(subject(), &code, 1).unwrap();
        assert_eq!(f.family(), Family::SmartWallet);
        assert_eq!(f.capabilities(), &[Capability::Upgrade]);
        // The same slot and DELEGATECALL with no interface stays a proxy.
        let mut proxy = vec![0x7f];
        proxy.extend(paralens_bytecode::proxy::EIP1967_IMPLEMENTATION_SLOT.0);
        proxy.extend([0x54, 0xf4, 0x00]);
        assert_eq!(
            classify(subject(), &proxy, 1).map(|f| f.family()),
            Some(Family::UpgradeableProxy)
        );
    }

    #[test]
    fn a_clone_cites_what_an_unmatched_implementation_can_do() {
        let clone = analyze(&clone_of("bebebebebebebebebebebebebebebebebebebebe"));
        let logic = analyze(&with_functions(
            &[],
            &["owner()", "transferOwnership(address)"],
        ));
        let f = classify_clone(subject(), &clone, &logic, None, 1).unwrap();
        assert_eq!(f.family(), Family::MinimalProxy);
        assert_eq!(f.capabilities(), &[Capability::HasOwner]);
        let Evidence::Bytecode { code_hash, detail } = &f.evidence()[1] else {
            unreachable!()
        };
        assert_eq!(*code_hash, logic.code_hash);
        assert!(detail.starts_with("the implementation 0xBEbe"), "{detail}");
    }
}
