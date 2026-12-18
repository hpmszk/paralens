use std::collections::BTreeSet;
use std::path::Path;

use alloy_primitives::B256;
use paralens_txn::registry::load_registry_from_yaml;
use tiny_keccak::{Hasher, Keccak};

#[test]
fn ethereum_registry_topics_and_selectors_match_signatures() {
    let snapshot = ethereum_registry();

    for event in &snapshot.events {
        assert_eq!(
            event.topic0,
            keccak256_b256(&event.signature),
            "topic0 must be keccak256(signature) for {}",
            event.signature
        );
    }

    for selector in &snapshot.selectors {
        let hash = keccak256(&selector.signature);
        assert_eq!(
            selector.selector,
            [hash[0], hash[1], hash[2], hash[3]],
            "selector must be first 4 bytes of keccak256(signature) for {}",
            selector.signature
        );
    }
}

#[test]
fn ethereum_registry_entries_have_sources() {
    let snapshot = ethereum_registry();

    for entry in &snapshot.contracts {
        assert_source(entry.source_url.as_deref(), "contract", &entry.protocol);
    }
    for entry in &snapshot.events {
        assert_source(entry.source_url.as_deref(), "event", &entry.signature);
    }
    for entry in &snapshot.selectors {
        assert_source(entry.source_url.as_deref(), "selector", &entry.signature);
    }
    for entry in &snapshot.asset_relations {
        assert_source(entry.source_url.as_deref(), "asset", &entry.asset);
    }
    for entry in &snapshot.factories {
        assert_source(entry.source_url.as_deref(), "factory", &entry.protocol);
    }
    for entry in &snapshot.bridges {
        assert_source(entry.source_url.as_deref(), "bridge", &entry.protocol);
    }
    for entry in &snapshot.aa_entrypoints {
        assert_source(entry.source_url.as_deref(), "aa_entrypoint", &entry.version);
    }
    for entry in &snapshot.fingerprints {
        assert_source(
            entry.source_url.as_deref(),
            "fingerprint",
            &format!("{:?}", entry.role),
        );
    }
}

#[test]
fn ethereum_registry_has_no_duplicate_contract_role_ranges() {
    let snapshot = ethereum_registry();
    let mut seen = BTreeSet::new();

    for entry in &snapshot.contracts {
        let key = (
            entry.chain_id,
            entry.address,
            entry.role.clone(),
            entry.protocol.clone(),
            entry.valid_from_block,
            entry.valid_to_block,
        );
        assert!(
            seen.insert(key),
            "duplicate contract entry for {} {} {:?}",
            entry.protocol,
            entry.address,
            entry.role
        );
    }
}

fn ethereum_registry() -> paralens_txn::registry::RegistrySnapshot {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/registry/ethereum_v1.yaml");
    load_registry_from_yaml(&path).expect("ethereum registry loads")
}

fn assert_source(source_url: Option<&str>, kind: &str, label: &str) {
    assert!(
        source_url.is_some_and(|url| url.starts_with("https://") && url.len() > 8),
        "{kind} entry must have https source_url: {label}"
    );
}

fn keccak256_b256(signature: &str) -> B256 {
    B256::from(keccak256(signature))
}

fn keccak256(signature: &str) -> [u8; 32] {
    let mut hasher = Keccak::v256();
    let mut output = [0u8; 32];
    hasher.update(signature.as_bytes());
    hasher.finalize(&mut output);
    output
}
