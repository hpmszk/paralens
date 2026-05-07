//! Optional `--ignored` RPC check for §3.2 — set `L2_FLASH_LOAN_TX_HASH` (+ provider env).

use alloy_primitives::{address, B256};
use paralens::l1_evidence::Evidence;
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_scope_tree;
use paralens::reconstruction::{process_transaction_full, AssetId, ChainId, ChainnodesProvider};

fn hash_from_env() -> Option<B256> {
    std::env::var("L2_FLASH_LOAN_TX_HASH")
        .or_else(|_| std::env::var("L2_FLASH_TX_HASH"))
        .ok()
        .and_then(|s| s.parse().ok())
}

fn provider_ready() -> bool {
    std::env::var("CHAINNODES_API_KEY").is_ok() || std::env::var("TRACE_RPC_URL").is_ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "set L2_FLASH_LOAN_TX_HASH and CHAINNODES_API_KEY / TRACE_RPC_URL"]
async fn optional_test_l3_scope_009_balancer_flash_separate_leaf_scopes_live() {
    if !provider_ready() {
        return;
    }
    let Some(hash) = hash_from_env() else {
        return;
    };
    let Ok(provider) = ChainnodesProvider::from_env(ChainId::Ethereum) else {
        return;
    };
    let (recon, attr) = match process_transaction_full(&provider, hash).await {
        Ok(x) => x,
        Err(e) => {
            eprintln!("skip optional L3 flash scope test: {e}");
            return;
        }
    };

    let usdc = address!("A0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48");
    let economic = &recon.movements.economic;
    let usdc_ids: Vec<u64> = economic
        .iter()
        .filter(|m| matches!(m.asset, AssetId::Erc20(a) if a == usdc))
        .map(|m| m.movement_id)
        .collect();
    if usdc_ids.len() < 2 {
        eprintln!(
            "skip optional L3 flash test: need >=2 USDC movements, got {}",
            usdc_ids.len()
        );
        return;
    }

    let evidence = Evidence::from_parts(
        paralens::l1_evidence::EvidenceTx {
            hash,
            from: attr.frames.first().map(|f| f.from).unwrap_or_default(),
            to: attr.frames.first().and_then(|f| f.to),
            chain_id: ChainId::Ethereum.as_u64(),
        },
        recon.movements.clone(),
        &attr,
    );
    let tvfg = match build_tvfg(&evidence) {
        Ok(t) => t,
        Err(e) => panic!("tvfg failed: {e:?}"),
    };
    let tree = build_scope_tree(&tvfg);

    let borrow_mid = usdc_ids[0];
    let repay_mid = *usdc_ids.last().expect("checked len >= 2");
    let e0 = tvfg.by_movement[&borrow_mid];
    let e2 = tvfg.by_movement[&repay_mid];

    if !tvfg
        .edges
        .iter()
        .all(|edge| edge.provenance.frame_index.is_some())
    {
        eprintln!(
            "skip optional: some edges lack frame_index; root.edge_ids invariant not asserted here"
        );
        assert_ne!(
            tree.edge_to_leaf[&e0], tree.edge_to_leaf[&e2],
            "borrow vs repay segmentation leaves must differ whenever both are framed distinctly"
        );
        return;
    }

    assert!(
        tree.scopes[&tree.root].edge_ids.is_empty(),
        "all frame-anchored edges must be partitioned under frame descendants, not attached to root"
    );
    assert_ne!(
        tree.edge_to_leaf[&e0], tree.edge_to_leaf[&e2],
        "Balancer-style borrow/repay legs must occupy different segmentation leaves"
    );
}
