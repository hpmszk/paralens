//! Morpho Blue registry modeling — proves the engine recognizes Morpho as a
//! first-class protocol: the singleton resolves as a contract set, and each core
//! event topic0 resolves to the right lending semantic, gated by emitter role.

use alloy_primitives::{Address, B256};
use paralens_txn::reconstruction::attribution::types::AttributedLog;
use paralens_txn::registry::{
    load_embedded_ethereum_registry, ContractRole, EventSemantic, RegistryResolver,
};

const MORPHO: &str = "0xBBBBBBBBBB9cC5e90e3b3Af64bdAF62C37EEFFCb";
const AT_BLOCK: u64 = 20_000_000;

fn topic(hex: &str) -> B256 {
    hex.parse().expect("valid topic0")
}

/// Build a log emitted by the Morpho singleton carrying `topic0`.
fn morpho_log(topic0: B256) -> AttributedLog {
    AttributedLog {
        log_index: 0,
        frame_index: 0,
        address: MORPHO.parse::<Address>().unwrap(),
        // topic1 = market id; topic2/3 = indexed addresses (values irrelevant here).
        topics: vec![topic0, B256::ZERO, B256::ZERO, B256::ZERO],
        data: vec![0u8; 64],
    }
}

fn resolves_to_semantic(topic0: &str, want: EventSemantic) {
    let reg = load_embedded_ethereum_registry().expect("embedded registry loads");
    let log = morpho_log(topic(topic0));
    let evidence = reg.resolve_event(1, &log, AT_BLOCK);
    let got: Vec<EventSemantic> = evidence
        .iter()
        .filter_map(|e| reg.event_semantic(e))
        .collect();
    assert!(
        got.contains(&want),
        "Morpho topic0 {topic0} should resolve to {want:?}, got {got:?}"
    );
}

#[test]
fn morpho_singleton_is_a_lending_pool_contract_set() {
    let reg = load_embedded_ethereum_registry().expect("embedded registry loads");
    let contracts = reg.contracts_by_protocol(1, "morpho_blue");
    assert_eq!(contracts.len(), 1, "one Morpho Blue singleton");
    let singleton = contracts[0];
    assert_eq!(
        singleton.address,
        MORPHO.parse::<Address>().unwrap(),
        "the Morpho Blue singleton address"
    );
    assert_eq!(singleton.role, ContractRole::LendingPool);
}

#[test]
fn morpho_supply_resolves_to_deposit() {
    resolves_to_semantic(
        "0xedf8870433c83823eb071d3df1caa8d008f12f6440918c20d75a3602cda30fe0",
        EventSemantic::Deposit,
    );
}

#[test]
fn morpho_withdraw_resolves_to_withdraw() {
    resolves_to_semantic(
        "0xa56fc0ad5702ec05ce63666221f796fb62437c32db1aa1aa075fc6484cf58fbf",
        EventSemantic::Withdraw,
    );
}

#[test]
fn morpho_borrow_resolves_to_borrow() {
    resolves_to_semantic(
        "0x570954540bed6b1304a87dfe815a5eda4a648f7097a16240dcd85c9b5fd42a43",
        EventSemantic::Borrow,
    );
}

#[test]
fn morpho_repay_resolves_to_repay() {
    resolves_to_semantic(
        "0x52acb05cebbd3cd39715469f22afbf5a17496295ef3bc9bb5944056c63ccaa09",
        EventSemantic::Repay,
    );
}

#[test]
fn morpho_liquidate_resolves_to_liquidation() {
    resolves_to_semantic(
        "0xa4946ede45d0c6f06a0f5ce92c9ad3b4751452d2fe0e25010783bcab57a67e41",
        EventSemantic::Liquidation,
    );
}

#[test]
fn metamorpho_vaults_form_a_contract_set_with_share_relations() {
    let reg = load_embedded_ethereum_registry().expect("embedded registry loads");
    let vaults = reg.contracts_by_protocol(1, "metamorpho");
    assert_eq!(
        vaults.len(),
        10,
        "ten chain-verified MetaMorpho vaults seeded"
    );
    assert!(vaults.iter().all(|v| v.role == ContractRole::Vault));

    // The share tokens resolve as ERC-4626 relations — the first in the registry.
    use paralens_txn::reconstruction::AssetId;
    use paralens_txn::registry::AssetRelationKind;
    let steak_usdc: Address = "0xBEEF01735c132Ada46AA9aA4c54623cAA92A64CB"
        .parse()
        .unwrap();
    let refs = reg.resolve_asset(1, AssetId::Erc20(steak_usdc), AT_BLOCK);
    let kinds: Vec<_> = refs
        .iter()
        .filter_map(|r| reg.asset_relation_kind(r))
        .collect();
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, AssetRelationKind::Erc4626Share)),
        "steakUSDC share must carry Erc4626Share, got {kinds:?}"
    );
}
