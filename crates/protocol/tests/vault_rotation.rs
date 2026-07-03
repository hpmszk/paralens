//! MetaMorpho vault rollups — hermetic: allocator rotation is derived from
//! actions whose `on_behalf` is a known vault.

use std::collections::BTreeMap;

use paralens::morpho::MorphoAction;
use paralens_protocol::{build_vaults, ProtocolTx, TxMorphoAction};

const VAULT: &str = "0xbeef01735c132ada46aa9aa4c54623caa92a64cb";
const ALLOCATOR: &str = "0xa110ca708";

fn tx(action: MorphoAction, market: &str, on_behalf: &str, net_usd: Option<f64>) -> ProtocolTx {
    ProtocolTx {
        tx_hash: format!("0x{market}{}", action.as_str()),
        block: 1,
        date: "2026-06-01".to_string(),
        signer: ALLOCATOR.to_string(),
        actor: ALLOCATOR.to_string(),
        intent: "Lending deposit".to_string(),
        intent_label: String::new(),
        reverted: false,
        net_usd,
        realized_pnl_usd: None,
        tx_to: VAULT.to_string(),
        scoped_address: VAULT.to_string(),
        protocols: vec!["morpho_blue".to_string()],
        contracts_called: Vec::new(),
        tokens_in: Vec::new(),
        tokens_out: Vec::new(),
        behavioral_tags: Vec::new(),
        morpho_actions: vec![TxMorphoAction {
            market_id: market.to_string(),
            action,
            on_behalf: Some(on_behalf.to_string()),
            counterparty: None,
        }],
        tx_selector: String::new(),
        batch_legs: Vec::new(),
    }
}

#[test]
fn vault_rotation_signs_market_deltas() {
    let mut labels = BTreeMap::new();
    labels.insert(VAULT.to_string(), "Steakhouse USDC (steakUSDC)".to_string());
    let txs = vec![
        // Vault rotates: out of market A ($3000), into market B ($5000).
        tx(MorphoAction::Withdraw, "0xmarket_a", VAULT, Some(3000.0)),
        tx(MorphoAction::Supply, "0xmarket_b", VAULT, Some(5000.0)),
        tx(MorphoAction::Supply, "0xmarket_b", VAULT, None), // unpriced supply still counts
        // A non-vault user in the same feed must not be attributed.
        tx(MorphoAction::Supply, "0xmarket_a", "0xuser1", Some(100.0)),
    ];
    let vaults = build_vaults(&txs, &labels);
    assert_eq!(vaults.len(), 1);
    let v = &vaults[0];
    assert_eq!(v.name, "Steakhouse USDC (steakUSDC)");
    assert_eq!(v.actions_total, 3);
    assert_eq!(v.drivers, vec![ALLOCATOR.to_string()]);
    // Net: +5000 into B, −3000 out of A = +2000.
    assert!((v.net_flow_usd.unwrap() - 2000.0).abs() < 1.0);
    // Largest move first: B (into), then A (out_of).
    assert_eq!(v.allocation_changes[0].market_id, "0xmarket_b");
    assert_eq!(v.allocation_changes[0].direction, "into");
    assert_eq!(v.allocation_changes[0].supplies, 2);
    assert_eq!(v.allocation_changes[1].market_id, "0xmarket_a");
    assert_eq!(v.allocation_changes[1].direction, "out_of");
}

#[test]
fn no_labels_means_no_vault_attribution() {
    let txs = vec![tx(MorphoAction::Supply, "0xm", VAULT, Some(100.0))];
    assert!(build_vaults(&txs, &BTreeMap::new()).is_empty());
}
