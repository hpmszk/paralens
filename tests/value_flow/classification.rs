use alloy_primitives::{address, Address, B256, U256};

use paralens::enrichment::{EnrichedTransfer, ProtocolHints, TransferRef};
use paralens::reconstruction::attribution::{
    AttributedLog, AttributedTransaction, CallType, DataQuality, ExecutionFrame,
};
use paralens::reconstruction::trace_rpc::ProviderId;
use paralens::reconstruction::AssetId;
use paralens::value_flow::{
    build_tvfg, classify_l3_transaction, residual_deltas, tx_context_from_attribution, ChainSpec,
    ClassificationStatus, Role, TxContext, UnknownReason,
};

const USER_OPERATION_EVENT_TOPIC0: B256 = B256::new([
    0x49, 0x62, 0x8f, 0xd1, 0x47, 0x10, 0x06, 0xc1, 0x48, 0x2d, 0xa8, 0x80, 0x28, 0xe9, 0xce, 0x4d,
    0xbb, 0x08, 0x0b, 0x81, 0x5c, 0x9b, 0x03, 0x44, 0xd3, 0x9e, 0x5a, 0x8e, 0x6e, 0xc1, 0x41, 0x9f,
]);

#[test]
fn non_aa_transaction_context_does_not_index_empty_user_ops() {
    let signer = address!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let to = address!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let attr = AttributedTransaction {
        tx_hash: B256::repeat_byte(0x11),
        provider_id: ProviderId::Chainnodes,
        frames: vec![ExecutionFrame {
            frame_index: 0,
            parent_index: None,
            trace_address: Vec::new(),
            child_ordinal: 0,
            depth: 1,
            call_type: CallType::TopLevel,
            from: signer,
            to: Some(to),
            value: U256::ZERO,
            sighash: None,
            gas_used: 0,
            error: None,
        }],
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    };

    let ctx = tx_context_from_attribution(&attr, 1);

    assert!(!ctx.is_eip4337);
    assert_eq!(ctx.tx_from, signer);
    assert_eq!(ctx.tx_to, Some(to));
    assert_eq!(ctx.aa_sender, None);
    assert_eq!(ctx.aa_paymaster, None);
}

#[test]
fn single_user_operation_populates_tx_context_from_receipt_evidence() {
    let bundler = address!("2222222222222222222222222222222222222222");
    let sender = address!("1111111111111111111111111111111111111111");
    let paymaster = address!("3333333333333333333333333333333333333333");
    let attr = aa_attr(bundler, vec![(sender, Some(paymaster), 7)]);

    let ctx = tx_context_from_attribution(&attr, 1);

    assert!(ctx.is_eip4337);
    assert_eq!(ctx.tx_from, bundler);
    assert_eq!(ctx.aa_sender, Some(sender));
    assert_eq!(ctx.aa_paymaster, Some(paymaster));
}

#[test]
fn multiple_user_operations_are_marked_unsupported_not_guessed() {
    let bundler = address!("2222222222222222222222222222222222222222");
    let attr = aa_attr(
        bundler,
        vec![
            (
                address!("1111111111111111111111111111111111111111"),
                None,
                7,
            ),
            (
                address!("4444444444444444444444444444444444444444"),
                None,
                8,
            ),
        ],
    );
    let ctx = tx_context_from_attribution(&attr, 1);

    assert!(!ctx.is_eip4337);
    assert_eq!(ctx.aa_sender, None);

    let tvfg = empty_tvfg_for_context(&ctx);
    let report = classify_l3_transaction(&attr, &[], &tvfg);

    assert_eq!(report.status, ClassificationStatus::Unsupported);
    assert!(report
        .unknown_reasons
        .contains(&UnknownReason::MultipleUserOperationsUnsupported));
    assert!(report.attribution.economic_initiator.is_none());
}

#[test]
fn actor_preserves_ledger_economic_role_and_residuals_include_all_nonzero_nodes() {
    let actor = address!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let recipient = address!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let token = address!("cccccccccccccccccccccccccccccccccccccccc");
    let row = EnrichedTransfer {
        transfer_ref: TransferRef(0),
        frame_index: 0,
        call_type: CallType::TopLevel,
        caller: actor,
        storage_owner: token,
        sighash: None,
        event_signature: None,
        hints: ProtocolHints::default(),
        from: actor,
        to: recipient,
        raw_from: actor,
        raw_to: recipient,
        movement_asset: AssetId::Erc20(token),
        token_address: token,
        amount: U256::from(10u64),
        chain_spec_tags: Vec::new(),
    };
    let ctx = TxContext {
        tx_from: actor,
        tx_to: Some(token),
        chain_id: 1,
        is_eip4337: false,
        aa_sender: None,
        aa_paymaster: None,
    };

    let graph = build_tvfg(&[row], &ctx, &ChainSpec::default()).unwrap();
    let actor_roles = &graph.nodes[&graph.actor].roles;

    assert!(actor_roles.contains(&Role::Actor));
    assert!(actor_roles.contains(&Role::Sink));

    let residuals = residual_deltas(&graph);
    assert_eq!(residuals.len(), 2);
    assert!(residuals
        .iter()
        .any(|(addr, _, delta)| *addr == actor && delta.is_negative()));
    assert!(residuals
        .iter()
        .any(|(addr, _, delta)| *addr == recipient && delta.is_positive()));
}

fn aa_attr(bundler: Address, ops: Vec<(Address, Option<Address>, u32)>) -> AttributedTransaction {
    let entrypoint = address!("0000000071727de22e5e9d8baf0edac6f37da032");
    AttributedTransaction {
        tx_hash: B256::repeat_byte(0x99),
        provider_id: ProviderId::Chainnodes,
        frames: vec![ExecutionFrame {
            frame_index: 0,
            parent_index: None,
            trace_address: Vec::new(),
            child_ordinal: 0,
            depth: 1,
            call_type: CallType::TopLevel,
            from: bundler,
            to: Some(entrypoint),
            value: U256::ZERO,
            sighash: Some([0x1f, 0xad, 0x94, 0x8c]),
            gas_used: 0,
            error: None,
        }],
        attributed_logs: ops
            .into_iter()
            .map(|(sender, paymaster, log_index)| AttributedLog {
                log_index,
                frame_index: 0,
                address: entrypoint,
                topics: vec![
                    USER_OPERATION_EVENT_TOPIC0,
                    B256::repeat_byte(log_index as u8),
                    topic_address(sender),
                    paymaster.map(topic_address).unwrap_or(B256::ZERO),
                ],
                data: Vec::new(),
            })
            .collect(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

fn empty_tvfg_for_context(ctx: &TxContext) -> paralens::value_flow::TransactionValueFlow {
    build_tvfg(&[], ctx, &ChainSpec::default()).unwrap()
}

fn topic_address(address: Address) -> B256 {
    let mut bytes = [0u8; 32];
    bytes[12..32].copy_from_slice(address.as_slice());
    B256::from(bytes)
}
