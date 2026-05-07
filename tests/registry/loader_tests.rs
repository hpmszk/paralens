use std::path::Path;

use paralens::registry::{compute_snapshot_id, load_registry_from_yaml};

use crate::common::temp_yaml;

#[test]
fn load_starter_yaml_assigns_ids_and_snapshot_id() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/registry/ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path).expect("starter registry loads");

    assert!(snapshot.id.starts_with("blake3:"));
    assert_eq!(snapshot.id, compute_snapshot_id(&snapshot));
    assert!(snapshot.contracts.iter().all(|entry| entry.id > 0));
    assert!(snapshot.events.iter().all(|entry| entry.id > 0));
    assert!(snapshot.selectors.iter().all(|entry| entry.id > 0));
    assert_eq!(snapshot.built_at_block, 19_870_000);
}

#[test]
fn snapshot_id_is_deterministic_for_equivalent_yaml_ordering() {
    let yaml_a = r#"
built_at_block: 1
contracts:
  - address: "0x0000000000000000000000000000000000000002"
    chain_id: 1
    protocol: "two"
    role: "Router"
    valid_from_block: 0
    source: "Curated"
    confidence: "High"
  - address: "0x0000000000000000000000000000000000000001"
    chain_id: 1
    protocol: "one"
    role: "Vault"
    valid_from_block: 0
    source: "Authoritative"
    confidence: "High"
"#;
    let yaml_b = r#"
contracts:
  - confidence: "High"
    source: "Authoritative"
    valid_from_block: 0
    role: "Vault"
    protocol: "one"
    chain_id: 1
    address: "0x0000000000000000000000000000000000000001"
  - confidence: "High"
    source: "Curated"
    valid_from_block: 0
    role: "Router"
    protocol: "two"
    chain_id: 1
    address: "0x0000000000000000000000000000000000000002"
built_at_block: 1
"#;

    let path_a = temp_yaml("determinism_a", yaml_a);
    let path_b = temp_yaml("determinism_b", yaml_b);
    let a = load_registry_from_yaml(&path_a).expect("yaml a loads");
    let b = load_registry_from_yaml(&path_b).expect("yaml b loads");

    assert_eq!(a.id, b.id);
    assert_eq!(a.contracts, b.contracts);
}
