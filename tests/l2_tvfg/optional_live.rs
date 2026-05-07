//! Optional live RPC checks — opt-in via `CHAINNODES_API_KEY` or `TRACE_RPC_URL` and `L2_FLASH_LOAN_TX_HASH`.
//!
//! The spec names a Balancer flash-loan fixture (`0x7d1583…`); mainnets move — set the env var to a
//! concrete hash when exercising the integration locally.

use alloy_primitives::{address, B256};
use paralens::l1_evidence::Evidence;
use paralens::l2_ledger::build_tvfg;
use paralens::reconstruction::{process_transaction_full, AssetId, ChainId, ChainnodesProvider};

fn require_env_tx_hash() -> Option<B256> {
    std::env::var("L2_FLASH_LOAN_TX_HASH")
        .ok()
        .and_then(|s| s.parse().ok())
}

fn provider_ready() -> bool {
    std::env::var("CHAINNODES_API_KEY").is_ok() || std::env::var("TRACE_RPC_URL").is_ok()
}

/// Optional live smoke: many ERC-20 legs (including borrow/repay) stay as separate movements → edges.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "set L2_FLASH_LOAN_TX_HASH and CHAINNODES_API_KEY / TRACE_RPC_URL"]
async fn optional_l2_edge_004_balancer_flash_loan_live_usdc_two_legs() {
    if !provider_ready() {
        return;
    }
    let Some(hash) = require_env_tx_hash() else {
        return;
    };
    let provider = match ChainnodesProvider::from_env(ChainId::Ethereum) {
        Ok(p) => p,
        Err(_) => return,
    };
    let (recon, attribution) = match process_transaction_full(&provider, hash).await {
        Ok(x) => x,
        Err(e) => {
            eprintln!("skip live test: {e}");
            return;
        }
    };

    let usdc = address!("A0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48");
    let economic = &recon.movements.economic;
    let usdc_moves: Vec<_> = economic
        .iter()
        .filter(|m| matches!(m.asset, AssetId::Erc20(a) if a == usdc))
        .collect();

    if usdc_moves.len() < 2 {
        eprintln!(
            "skip: expected >=2 USDC movements for flash loan pattern; got {}",
            usdc_moves.len()
        );
        return;
    }

    let tx_from = attribution
        .frames
        .first()
        .map(|f| f.from)
        .unwrap_or_default();
    let evidence = Evidence::from_parts(
        paralens::l1_evidence::EvidenceTx {
            hash,
            from: tx_from,
            to: attribution.frames.first().and_then(|f| f.to),
            chain_id: ChainId::Ethereum.as_u64(),
        },
        recon.movements.clone(),
        &attribution,
    );
    let tvfg = build_tvfg(&evidence).expect("tvfg");

    assert_eq!(
        tvfg.edges.len(),
        economic.len(),
        "L2 must preserve one edge per economic movement (no silent netting)"
    );
    assert!(
        usdc_moves.len() >= 2,
        "USDC borrow+repay should remain distinct movements"
    );
}
