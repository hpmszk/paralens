use std::collections::BTreeMap;

use alloy_primitives::{B256, U256};
use paralens::l1_evidence::{Evidence, EvidenceTx, OpaqueNonValueEvent};
use paralens::l3_structure::StructuralPrimitiveKind;
use paralens::l4_meaning::{
    build_l4_meaning_from_evidence, L4BuildOptions, MotifKind, MotifStatus,
};
use paralens::reconstruction::attribution::{AttributedLog, CallType, ExecutionFrame};
use paralens::reconstruction::{AssetId, Movement, MovementOrigin, MovementSource, Movements};
use paralens::registry::{
    ContractEntry, ContractRole, EventEntry, EventFieldSchema, EventSemantic, FieldLocation,
    RegistryConfidence, RegistryResolverImpl, RegistrySnapshot, RegistrySourceKind, SemanticField,
};

use crate::common::{addr, edge_spec, l3, lane, primitive, tvfg, NoopResolver};

#[test]
fn swap_event_in_same_scope_upgrades_structural_exchange() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let tvfg = tvfg(&[edge_spec(1, 2, asset_a, 100), edge_spec(2, 1, asset_b, 200)]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::ExchangeLeg,
        Some(addr(1)),
        vec![0, 1],
        &tvfg,
    );
    let mut l3 = l3(&tvfg, vec![primitive]);
    l3.scopes
        .scopes
        .get_mut(&0)
        .expect("root scope")
        .log_indices
        .insert(10);

    let swap_topic = B256::repeat_byte(0xd7);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![log(10, addr(2), swap_topic, Vec::new())],
        Vec::new(),
    );
    let resolver =
        resolver_with_event(addr(2), ContractRole::Pool, swap_topic, EventSemantic::Swap);

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::ProtocolSwap);
    assert_eq!(l4.motifs[0].status, MotifStatus::Proven);
}

#[test]
fn empty_registry_keeps_structural_exchange_non_unknown() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let tvfg = tvfg(&[edge_spec(1, 2, asset_a, 100), edge_spec(2, 1, asset_b, 200)]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::ExchangeLeg,
        Some(addr(1)),
        vec![0, 1],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![primitive]);
    let evidence = evidence_with_logs(&tvfg, Vec::new(), Vec::new());

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &NoopResolver,
        &L4BuildOptions::default(),
    );

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::StructuralExchange);
    assert_eq!(l4.motifs[0].status, MotifStatus::StructurallyClosed);
}

#[test]
fn raw_flash_loan_log_upgrades_round_trip() {
    let asset = lane(3);
    let tvfg = tvfg(&[edge_spec(1, 2, asset, 1_000), edge_spec(2, 1, asset, 1_000)]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::RoundTripEnvelope,
        Some(addr(2)),
        vec![0, 1],
        &tvfg,
    );
    let mut l3 = l3(&tvfg, vec![primitive]);
    l3.scopes
        .scopes
        .get_mut(&0)
        .expect("root scope")
        .log_indices
        .insert(20);

    let flash_topic = B256::repeat_byte(0x0d);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![log(20, addr(1), flash_topic, Vec::new())],
        Vec::new(),
    );
    let resolver = resolver_with_event(
        addr(1),
        ContractRole::Vault,
        flash_topic,
        EventSemantic::FlashLoan,
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::FlashLoan);
    assert_eq!(l4.motifs[0].status, MotifStatus::Proven);
}

#[test]
fn approval_log_emits_semantic_approval_motif() {
    let tvfg = tvfg(&[]);
    let l3 = l3(&tvfg, Vec::new());
    let approval_topic = B256::repeat_byte(0x8c);
    let mut approval_amount = vec![0u8; 32];
    approval_amount[31] = 1;
    let evidence = evidence_with_logs(
        &tvfg,
        vec![log(30, addr(0xaa), approval_topic, approval_amount)],
        vec![OpaqueNonValueEvent {
            id: 30,
            log_index: 30,
            frame_index: 0,
            emitter: addr(0xaa),
            topic0: Some(approval_topic),
            data_len: 32,
            evidence: Vec::new(),
        }],
    );
    let resolver = resolver_with_event(
        addr(0xaa),
        ContractRole::Token,
        approval_topic,
        EventSemantic::Approval,
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::ApprovalGrant);
    assert_eq!(l4.motifs[0].status, MotifStatus::Proven);
}

#[test]
fn wallet_tax_sent_log_emits_tax_extraction_motif() {
    let tvfg = tvfg(&[]);
    let l3 = l3(&tvfg, Vec::new());
    let tax_topic = B256::repeat_byte(0x7a);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![log(40, addr(0xaa), tax_topic, vec![0u8; 96])],
        vec![OpaqueNonValueEvent {
            id: 40,
            log_index: 40,
            frame_index: 0,
            emitter: addr(0xaa),
            topic0: Some(tax_topic),
            data_len: 96,
            evidence: Vec::new(),
        }],
    );
    let resolver = resolver_with_event(
        addr(0xaa),
        ContractRole::Token,
        tax_topic,
        EventSemantic::WalletTaxSent,
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::TaxExtraction);
    assert_eq!(l4.motifs[0].status, MotifStatus::Proven);
    assert_eq!(l4.motifs[0].non_value_events, vec![40]);
}

#[test]
fn liquidation_with_schema_binds_data_word_liquidator() {
    let liquidator = addr(0x02);
    let pool = addr(0x03);
    let borrower = addr(0x04);
    let liquidation_topic = B256::repeat_byte(0xe4);
    let tvfg = tvfg(&[
        edge_spec(2, 3, lane(0xaa), 100),
        edge_spec(3, 2, lane(0xbb), 120),
    ]);
    let mut l3 = l3(&tvfg, Vec::new());
    l3.scopes
        .scopes
        .get_mut(&0)
        .expect("root scope")
        .log_indices
        .insert(10);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![AttributedLog {
            log_index: 10,
            frame_index: 0,
            address: pool,
            topics: vec![
                liquidation_topic,
                address_topic(addr(1)),
                address_topic(addr(0)),
                address_topic(borrower),
            ],
            data: liquidation_data(liquidator),
        }],
        vec![OpaqueNonValueEvent {
            id: 10,
            log_index: 10,
            frame_index: 0,
            emitter: pool,
            topic0: Some(liquidation_topic),
            data_len: 128,
            evidence: Vec::new(),
        }],
    );
    let resolver = resolver_with_event_with_schema(
        pool,
        ContractRole::LendingPool,
        liquidation_topic,
        EventSemantic::Liquidation,
        Some(liquidation_schema(FieldLocation::DataWord(2))),
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    let liquidation = l4
        .motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::Liquidate)
        .expect("liquidation motif");
    assert_eq!(liquidation.actor, Some(liquidator));
    assert_eq!(liquidation.input_edges, vec![0]);
    assert_eq!(liquidation.output_edges, vec![1]);
    assert!(liquidation.counterparties.contains(&borrower));
}

#[test]
fn liquidation_with_topic4_liquidator() {
    let liquidator = addr(0x02);
    let pool = addr(0x03);
    let borrower = addr(0x04);
    let liquidation_topic = B256::repeat_byte(0xe5);
    let tvfg = tvfg(&[
        edge_spec(2, 3, lane(0xaa), 100),
        edge_spec(3, 2, lane(0xbb), 120),
    ]);
    let mut l3 = l3(&tvfg, Vec::new());
    l3.scopes
        .scopes
        .get_mut(&0)
        .expect("root scope")
        .log_indices
        .insert(11);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![AttributedLog {
            log_index: 11,
            frame_index: 0,
            address: pool,
            topics: vec![
                liquidation_topic,
                address_topic(addr(1)),
                address_topic(addr(0)),
                address_topic(borrower),
                address_topic(liquidator),
            ],
            data: Vec::new(),
        }],
        vec![OpaqueNonValueEvent {
            id: 11,
            log_index: 11,
            frame_index: 0,
            emitter: pool,
            topic0: Some(liquidation_topic),
            data_len: 0,
            evidence: Vec::new(),
        }],
    );
    let resolver = resolver_with_event_with_schema(
        pool,
        ContractRole::LendingPool,
        liquidation_topic,
        EventSemantic::Liquidation,
        Some(liquidation_schema(FieldLocation::Topic(4))),
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    let liquidation = l4
        .motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::Liquidate)
        .expect("liquidation motif");
    assert_eq!(liquidation.actor, Some(liquidator));
    assert_eq!(liquidation.input_edges, vec![0]);
    assert_eq!(liquidation.output_edges, vec![1]);
    assert!(liquidation.counterparties.contains(&borrower));
}

#[test]
fn missing_schema_falls_back_to_hardcoded() {
    let liquidator = addr(0x02);
    let pool = addr(0x03);
    let borrower = addr(0x04);
    let liquidation_topic = B256::repeat_byte(0xe6);
    let tvfg = tvfg(&[
        edge_spec(2, 3, lane(0xaa), 100),
        edge_spec(3, 2, lane(0xbb), 120),
    ]);
    let mut l3 = l3(&tvfg, Vec::new());
    l3.scopes
        .scopes
        .get_mut(&0)
        .expect("root scope")
        .log_indices
        .insert(12);
    let evidence = evidence_with_logs(
        &tvfg,
        vec![AttributedLog {
            log_index: 12,
            frame_index: 0,
            address: pool,
            topics: vec![
                liquidation_topic,
                address_topic(addr(1)),
                address_topic(addr(0)),
                address_topic(borrower),
            ],
            data: liquidation_data(liquidator),
        }],
        vec![OpaqueNonValueEvent {
            id: 12,
            log_index: 12,
            frame_index: 0,
            emitter: pool,
            topic0: Some(liquidation_topic),
            data_len: 128,
            evidence: Vec::new(),
        }],
    );
    let resolver = resolver_with_event(
        pool,
        ContractRole::LendingPool,
        liquidation_topic,
        EventSemantic::Liquidation,
    );

    let l4 = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &resolver,
        &L4BuildOptions::default(),
    );

    let liquidation = l4
        .motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::Liquidate)
        .expect("liquidation motif");
    assert_eq!(liquidation.actor, Some(liquidator));
    assert_eq!(liquidation.input_edges, vec![0]);
    assert_eq!(liquidation.output_edges, vec![1]);
    assert!(liquidation.counterparties.contains(&borrower));
}

fn evidence_with_logs(
    tvfg: &paralens::l2_ledger::tvfg::TVFG,
    logs: Vec<AttributedLog>,
    non_value_events: Vec<OpaqueNonValueEvent>,
) -> Evidence {
    Evidence {
        tx: EvidenceTx {
            hash: B256::ZERO,
            from: addr(0x90),
            to: Some(addr(0x91)),
            chain_id: 1,
            block_number: 100,
        },
        movements: Movements {
            economic: tvfg
                .edges
                .iter()
                .map(|edge| movement_for_edge(tvfg, edge))
                .collect(),
            non_economic: Vec::new(),
        },
        frames: vec![ExecutionFrame {
            frame_index: 0,
            parent_index: None,
            trace_address: Vec::new(),
            child_ordinal: 0,
            depth: 0,
            call_type: CallType::Call,
            from: addr(0x90),
            to: Some(addr(0x91)),
            value: U256::ZERO,
            sighash: None,
            gas_used: 0,
            error: None,
        }],
        logs,
        non_value_events,
    }
}

fn movement_for_edge(
    tvfg: &paralens::l2_ledger::tvfg::TVFG,
    edge: &paralens::l2_ledger::tvfg::Edge,
) -> Movement {
    Movement {
        movement_id: edge.provenance.movement_id,
        from: tvfg.nodes[&edge.from].address,
        to: tvfg.nodes[&edge.to].address,
        asset: AssetId::Erc20(addr(edge.id as u8)),
        amount: edge.amount,
        execution_index: edge.provenance.execution_index,
        execution_caller: edge.provenance.execution_caller,
        call_depth: edge.provenance.call_depth,
        origin: MovementOrigin::Erc20TransferLog,
        log_index: edge.provenance.log_index,
        trace_raw_index: edge.provenance.trace_raw_index,
        frame_index: edge.provenance.frame_index,
        movement_source: MovementSource::Log,
        host_trace_depth: edge.provenance.host_trace_depth,
        origin_trace: edge.provenance.trace_address.clone(),
        origin_uncertain: edge.provenance.origin_uncertain,
    }
}

fn log(
    index: u32,
    address: alloy_primitives::Address,
    topic0: B256,
    data: Vec<u8>,
) -> AttributedLog {
    AttributedLog {
        log_index: index,
        frame_index: 0,
        address,
        topics: vec![topic0],
        data,
    }
}

fn address_topic(address: alloy_primitives::Address) -> B256 {
    let mut bytes = [0u8; 32];
    bytes[12..32].copy_from_slice(address.as_slice());
    B256::from(bytes)
}

fn liquidation_data(liquidator: alloy_primitives::Address) -> Vec<u8> {
    let mut data = vec![0u8; 128];
    data[64 + 12..64 + 32].copy_from_slice(liquidator.as_slice());
    data
}

fn liquidation_schema(liquidator: FieldLocation) -> EventFieldSchema {
    EventFieldSchema {
        fields: BTreeMap::from([
            (SemanticField::Collateral, FieldLocation::Topic(1)),
            (SemanticField::Debt, FieldLocation::Topic(2)),
            (SemanticField::User, FieldLocation::Topic(3)),
            (SemanticField::Liquidator, liquidator),
        ]),
    }
}

fn resolver_with_event(
    emitter: alloy_primitives::Address,
    role: ContractRole,
    topic0: B256,
    semantic: EventSemantic,
) -> RegistryResolverImpl {
    resolver_with_event_with_schema(emitter, role, topic0, semantic, None)
}

fn resolver_with_event_with_schema(
    emitter: alloy_primitives::Address,
    role: ContractRole,
    topic0: B256,
    semantic: EventSemantic,
    schema: Option<EventFieldSchema>,
) -> RegistryResolverImpl {
    RegistryResolverImpl::new(RegistrySnapshot {
        id: "test".to_string(),
        built_at_block: 100,
        contracts: vec![ContractEntry {
            id: 1,
            chain_id: 1,
            address: emitter,
            protocol: "test_protocol".to_string(),
            version: None,
            role: role.clone(),
            valid_from_block: 0,
            valid_to_block: None,
            source: RegistrySourceKind::Authoritative,
            confidence: RegistryConfidence::High,
            source_url: None,
            source_note: None,
        }],
        events: vec![EventEntry {
            id: 2,
            topic0,
            signature: "TestEvent()".to_string(),
            protocol: "test_protocol".to_string(),
            action: format!("{semantic:?}"),
            semantic,
            schema,
            valid_emitter_roles: vec![role],
            source: RegistrySourceKind::Authoritative,
            confidence: RegistryConfidence::Medium,
            source_url: None,
            source_note: None,
        }],
        selectors: Vec::new(),
        capabilities: Vec::new(),
        asset_relations: Vec::new(),
        factories: Vec::new(),
        bridges: Vec::new(),
        aa_entrypoints: Vec::new(),
        fingerprints: Vec::new(),
    })
}
