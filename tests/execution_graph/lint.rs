use std::fs;
use std::path::Path;

#[test]
fn execution_graph_identifiers_avoid_semantic_terms_and_hash_collections() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/execution_graph");
    let forbidden = [
        "Economic",
        "NonEconomic",
        "Reentrant",
        "Liquidation",
        "Leverage",
        "Arbitrage",
        "Repay",
        "Deposit",
        "Withdraw",
        "Sandwich",
        "Backrun",
        "JIT",
        "Bundle",
        "MEV",
        "HashMap",
        "HashSet",
    ];

    for entry in fs::read_dir(root).expect("read execution_graph") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|v| v.to_str()) != Some("rs") {
            continue;
        }
        let content = fs::read_to_string(&path).expect("read file");
        for token in forbidden {
            assert!(
                !content.contains(token),
                "forbidden token '{token}' in {}",
                path.display()
            );
        }
    }
}
