use alloy_primitives::{Address, U256};

use crate::enrichment::{EnrichedTransfer, ProtocolHints, TransferRef};
use crate::reconstruction::attribution::CallType;
use crate::reconstruction::AssetId;
use crate::value_flow::{build_tvfg, ChainSpec, Role, TxContext, TvfgBuildError};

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
    assert_eq!(first.roles.values().filter(|r| matches!(r, Role::Actor)).count(), 1);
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
