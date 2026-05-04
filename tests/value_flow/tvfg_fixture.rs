use alloy_primitives::{Address, U256};

use paralens::enrichment::{EnrichedTransfer, ProtocolHints, TransferRef};
use paralens::reconstruction::attribution::CallType;
use paralens::reconstruction::AssetId;
use paralens::value_flow::{build_tvfg, ChainSpec, Role, TvfgBuildError, TxContext};

#[test]
fn tvfg_basic_transfer_deterministic() {
    let alice = facet(0xaa);
    let bob = facet(0xbb);
    let token = facet(0xcc);

    let slice = vec![EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 10,
        call_type: CallType::TopLevel,
        caller: alice,
        storage_owner: alice,
        sighash: None,
        event_signature: None,
        hints: ProtocolHints::default(),
        from: alice,
        to: bob,
        raw_from: alice,
        raw_to: bob,
        movement_asset: AssetId::Erc20(token),
        token_address: token,
        amount: U256::from(1_000u64),
        chain_spec_tags: Vec::new(),
    }];

    let ctx = TxContext {
        tx_from: alice,
        tx_to: Some(token),
        chain_id: 1,
        is_eip4337: false,
        aa_sender: None,
        aa_paymaster: None,
    };

    let spec = ChainSpec::default();
    let first = build_tvfg(&slice, &ctx, &spec).unwrap();
    let second = build_tvfg(&slice, &ctx, &spec).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.edges.len(), 1);
    assert_eq!(
        first
            .roles
            .values()
            .filter(|r| r.contains(&Role::Actor))
            .count(),
        1
    );
}

/// ERC-20 bearer `from`/`to` must remain distinct from delegate `storage_owner`; collapsing them
/// produced false self-loops and broke routing (I2).
#[test]
fn delegate_storage_host_does_not_collapse_ledger_endpoints() {
    let actor = facet(0xaa);
    let counterparty = facet(0xbb);
    let token_host = facet(0xcc);

    let slice = vec![EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 0,
        call_type: CallType::Call,
        caller: actor,
        storage_owner: token_host,
        sighash: None,
        event_signature: None,
        hints: ProtocolHints::default(),
        from: counterparty,
        to: actor,
        raw_from: counterparty,
        raw_to: actor,
        movement_asset: AssetId::Erc20(token_host),
        token_address: token_host,
        amount: U256::from(50u64),
        chain_spec_tags: Vec::new(),
    }];

    let ctx = TxContext {
        tx_from: actor,
        tx_to: Some(token_host),
        chain_id: 1,
        is_eip4337: false,
        aa_sender: None,
        aa_paymaster: None,
    };

    let g = build_tvfg(&slice, &ctx, &ChainSpec::default()).unwrap();
    let e = &g.edges[0];
    assert_ne!(
        e.from, e.to,
        "ledger endpoints must not collapse onto storage_owner"
    );
    assert_eq!(g.nodes[&e.from].canonical_address, counterparty);
    assert_eq!(g.nodes[&e.to].canonical_address, actor);
    assert_eq!(e.evm_storage_host, token_host);
}

#[test]
fn aa_missing_sender_fails_closed() {
    let alice = facet(0x01);

    let row = EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 0,
        call_type: CallType::TopLevel,
        caller: alice,
        storage_owner: alice,
        sighash: None,
        event_signature: None,
        hints: ProtocolHints::default(),
        from: alice,
        to: facet(0x02),
        raw_from: alice,
        raw_to: facet(0x02),
        movement_asset: AssetId::NativeEth,
        token_address: Address::ZERO,
        amount: U256::from(1u64),
        chain_spec_tags: Vec::new(),
    };

    let ctx = TxContext {
        tx_from: alice,
        tx_to: None,
        chain_id: 1,
        is_eip4337: true,
        aa_sender: None,
        aa_paymaster: None,
    };

    let err = build_tvfg(&[row], &ctx, &ChainSpec::default()).unwrap_err();
    assert!(matches!(err, TvfgBuildError::AaMissingSender));
}

fn facet(marker: u8) -> Address {
    let mut limbs = [0u8; 20];
    limbs[19] = marker;
    Address::from(limbs)
}
