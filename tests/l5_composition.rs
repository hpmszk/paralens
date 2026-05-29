use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use paralens::l4_meaning::{
    ClaimConfidence, EdgeCoverage, L4Meaning, L4Quality, Motif, MotifKind, MotifProvenance,
    MotifStatus, SemanticAnnotations, SemanticScope, SemanticScopeKind,
};
use paralens::l5_composition::{compose_intents, IntentKind, IntentStatus};
use paralens::reconstruction::Movements;

const CLASSIFIER_VERSION: u32 = 42;

fn addr(last: u8) -> Address {
    let mut bytes = [0u8; 20];
    bytes[19] = last;
    Address::from(bytes)
}

fn motif(id: u32, kind: MotifKind, status: MotifStatus, actor: Option<Address>) -> Motif {
    Motif {
        id,
        kind,
        status,
        confidence: match status {
            MotifStatus::Proven | MotifStatus::StructurallyClosed => ClaimConfidence::High,
            MotifStatus::Candidate => ClaimConfidence::Low,
            MotifStatus::Refused => ClaimConfidence::Low,
        },
        scope_id: 0,
        actor,
        counterparties: Vec::new(),
        input_edges: Vec::new(),
        output_edges: Vec::new(),
        fee_edges: Vec::new(),
        envelope_shared_edges: Vec::new(),
        residual_edges: Vec::new(),
        non_value_events: Vec::new(),
        structural_primitives: Vec::new(),
        registry_evidence: Vec::new(),
        evidence: Vec::new(),
        provenance: MotifProvenance {
            registry_snapshot_id: "test".to_string(),
            detector_version: 1,
            detector_id: 1,
        },
        refusal_reasons: Vec::new(),
    }
}

fn l4(motifs: Vec<Motif>) -> L4Meaning {
    L4Meaning {
        annotations: SemanticAnnotations::default(),
        semantic_scopes: BTreeMap::new(),
        motifs,
        edge_coverage: BTreeMap::<ScopeId, EdgeCoverage>::new(),
        quality: L4Quality {
            structural_motifs_without_registry: 0,
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

fn evidence() -> Evidence {
    Evidence {
        tx: EvidenceTx {
            hash: B256::ZERO,
            from: addr(0x90),
            to: Some(addr(0x91)),
            chain_id: 1,
            block_number: 100,
        },
        movements: Movements::default(),
        frames: Vec::new(),
        logs: Vec::new(),
        non_value_events: Vec::new(),
    }
}

fn attribution() -> AttributionContext {
    AttributionContext {
        tx_signer: addr(0x90),
        tx_to: Some(addr(0x91)),
        gas_payer: addr(0x90),
        account_sender: None,
        operator: None,
        paymaster: None,
        authority_subject: Some(addr(0x90)),
        authority_status: AuthorityStatus::TxSignerOnly,
        beneficiary_candidates: Vec::new(),
        unsupported_reasons: Vec::new(),
    }
}

fn compose(l4: &L4Meaning) -> paralens::l5_composition::Intent {
    compose_intents(l4, &attribution(), &evidence(), CLASSIFIER_VERSION)
        .into_iter()
        .next()
        .expect("one primary intent")
}

fn compose_with_attribution(
    l4: &L4Meaning,
    attribution: &AttributionContext,
) -> paralens::l5_composition::Intent {
    compose_intents(l4, attribution, &evidence(), CLASSIFIER_VERSION)
        .into_iter()
        .next()
        .expect("one primary intent")
}

#[test]
fn simple_transfer_composes_simple_transfer() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::LinearTransfer,
        MotifStatus::StructurallyClosed,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::SimpleTransfer);
    assert_eq!(intent.status, IntentStatus::PartiallyProven);
    assert_eq!(intent.primary_motifs, vec![0]);
    assert_eq!(intent.actor, Some(addr(1)));
}

#[test]
fn wrap_only_composes_native_wrap_only() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::IdentityWrap,
        MotifStatus::Proven,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::NativeWrapOnly);
    assert_eq!(intent.status, IntentStatus::Proven);
}

#[test]
fn unwrap_only_composes_native_unwrap_only() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::IdentityUnwrap,
        MotifStatus::Proven,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::NativeUnwrapOnly);
    assert_eq!(intent.status, IntentStatus::Proven);
}

#[test]
fn single_protocol_swap_composes_swap() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::ProtocolSwap,
        MotifStatus::Proven,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.status, IntentStatus::Proven);
}

#[test]
fn single_structural_exchange_composes_partially_proven_swap() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::StructuralExchange,
        MotifStatus::StructurallyClosed,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.status, IntentStatus::PartiallyProven);
}

#[test]
fn single_structural_exchange_with_transfer_stays_swap() {
    let actor = addr(1);
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::StructuralExchange,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
        motif(
            1,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
}

#[test]
fn structural_exchanges_with_related_transfer_compose_aggregated_swap() {
    let actor = addr(1);
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::ApprovalGrant,
            MotifStatus::Proven,
            Some(actor),
        ),
        motif(
            1,
            MotifKind::StructuralExchange,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
        motif(
            2,
            MotifKind::StructuralExchange,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
        motif(
            3,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::AggregatedSwap);
    assert_eq!(intent.primary_motifs, vec![1, 2, 3]);
    assert_eq!(intent.secondary_motifs, vec![0]);
}

#[test]
fn flash_loan_with_inner_swap_composes_arbitrage() {
    let l4 = l4(vec![
        motif(
            2,
            MotifKind::ProtocolSwap,
            MotifStatus::Proven,
            Some(addr(1)),
        ),
        motif(1, MotifKind::FlashLoan, MotifStatus::Proven, Some(addr(1))),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Arbitrage);
    assert_eq!(intent.status, IntentStatus::Proven);
    assert_eq!(intent.primary_motifs, vec![1]);
    assert_eq!(intent.secondary_motifs, vec![2]);
}

#[test]
fn liquidation_with_exit_swap_composes_liquidation_arbitrage() {
    let bot = addr(0xb0);
    let l4 = l4(vec![
        motif(0, MotifKind::Liquidate, MotifStatus::Proven, Some(bot)),
        motif(1, MotifKind::ProtocolSwap, MotifStatus::Proven, Some(bot)),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LiquidationArbitrage);
    assert_eq!(intent.status, IntentStatus::Proven);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
    assert_eq!(intent.actor, Some(bot));
}

#[test]
fn contract_beneficiary_candidate_beats_tx_signer_when_motif_actor_unknown() {
    let bot = addr(0xb1);
    let mut attribution = attribution();
    attribution.beneficiary_candidates = vec![bot];
    let l4 = l4(vec![motif(
        0,
        MotifKind::ProtocolSwap,
        MotifStatus::Proven,
        None,
    )]);

    let intent = compose_with_attribution(&l4, &attribution);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.actor, Some(bot));
}

#[test]
fn lending_deposit_composes_lending_deposit() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::LendingDeposit,
        MotifStatus::Proven,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LendingDeposit);
    assert_eq!(intent.status, IntentStatus::Proven);
}

#[test]
fn lending_deposit_with_unknown_actor_transfer_uses_same_actor() {
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::LendingDeposit,
            MotifStatus::Proven,
            Some(addr(1)),
        ),
        motif(
            1,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            None,
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LendingDeposit);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
}

#[test]
fn repay_with_unknown_actor_transfer_uses_same_actor() {
    let l4 = l4(vec![
        motif(0, MotifKind::Repay, MotifStatus::Proven, Some(addr(1))),
        motif(
            1,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            None,
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Repay);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
}

#[test]
fn borrow_and_deposit_composes_leveraged_position_before_deposit_transfer() {
    let actor = addr(1);
    let l4 = l4(vec![
        motif(0, MotifKind::Borrow, MotifStatus::Proven, Some(actor)),
        motif(
            1,
            MotifKind::LendingDeposit,
            MotifStatus::Proven,
            Some(actor),
        ),
        motif(
            2,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LeveragedPositionOpen);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
}

#[test]
fn repay_and_withdraw_composes_leveraged_position_before_repay_transfer() {
    let actor = addr(1);
    let l4 = l4(vec![
        motif(0, MotifKind::Repay, MotifStatus::Proven, Some(actor)),
        motif(
            1,
            MotifKind::LendingWithdraw,
            MotifStatus::Proven,
            Some(actor),
        ),
        motif(
            2,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(actor),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LeveragedPositionClose);
    assert_eq!(intent.primary_motifs, vec![0, 1]);
}

#[test]
fn approval_only_composes_approval_only() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::ApprovalGrant,
        MotifStatus::Proven,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::ApprovalOnly);
    assert_eq!(intent.status, IntentStatus::Proven);
    assert_eq!(intent.primary_motifs, vec![0]);
}

#[test]
fn approval_plus_swap_composes_swap_with_approval_secondary() {
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::ApprovalGrant,
            MotifStatus::Proven,
            Some(addr(1)),
        ),
        motif(
            1,
            MotifKind::ProtocolSwap,
            MotifStatus::Proven,
            Some(addr(1)),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.status, IntentStatus::Proven);
    assert_eq!(intent.primary_motifs, vec![1]);
    assert_eq!(intent.secondary_motifs, vec![0]);
}

#[test]
fn bridge_deposit_with_routing_transfers_composes_bridge_deposit() {
    let user = addr(0xaa);
    let bridge = addr(0xbb);
    let l4 = l4(vec![
        motif(
            2,
            MotifKind::BridgeDepositLocal,
            MotifStatus::Proven,
            Some(user),
        ),
        motif(
            0,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(bridge),
        ),
        motif(
            1,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(bridge),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::BridgeDeposit);
    assert_eq!(intent.status, IntentStatus::PartiallyProven);
    assert_eq!(intent.primary_motifs, vec![0, 1, 2]);
}

#[test]
fn liquidity_remove_with_pool_transfers_composes_liquidity_removal() {
    let user = addr(0xaa);
    let pool = addr(0xbb);
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::LiquidityRemove,
            MotifStatus::Candidate,
            Some(user),
        ),
        motif(
            1,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(pool),
        ),
        motif(
            2,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(pool),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LiquidityRemoval);
    assert_eq!(intent.primary_motifs, vec![0, 1, 2]);
}

#[test]
fn liquidity_remove_with_exit_swap_composes_liquidity_removal() {
    let user = addr(0xaa);
    let pool = addr(0xbb);
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::LiquidityRemove,
            MotifStatus::Candidate,
            Some(user),
        ),
        motif(
            1,
            MotifKind::StructuralExchange,
            MotifStatus::StructurallyClosed,
            Some(user),
        ),
        motif(
            2,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(pool),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::LiquidityRemoval);
    assert_eq!(intent.primary_motifs, vec![0, 1, 2]);
}

#[test]
fn swap_with_router_transfers_and_approval_composes_swap() {
    let user = addr(0xaa);
    let router = addr(0xbb);
    let l4 = l4(vec![
        motif(
            0,
            MotifKind::ApprovalGrant,
            MotifStatus::Proven,
            Some(user),
        ),
        motif(
            1,
            MotifKind::StructuralExchange,
            MotifStatus::StructurallyClosed,
            Some(router),
        ),
        motif(
            2,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(user),
        ),
        motif(
            3,
            MotifKind::LinearTransfer,
            MotifStatus::StructurallyClosed,
            Some(router),
        ),
    ]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.primary_motifs, vec![1, 2, 3]);
    assert_eq!(intent.secondary_motifs, vec![0]);
}

#[test]
fn single_user_operation_scope_overrides_actor() {
    let mut l4 = l4(vec![motif(
        0,
        MotifKind::ProtocolSwap,
        MotifStatus::Proven,
        Some(addr(0xb0)),
    )]);
    l4.semantic_scopes.insert(
        0,
        vec![SemanticScope {
            scope_id: 0,
            kind: SemanticScopeKind::SingleUserOperation {
                sender: addr(0xaa),
                paymaster: None,
            },
            registry_evidence: Vec::new(),
            evidence: Vec::new(),
        }],
    );

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::Swap);
    assert_eq!(intent.actor, Some(addr(0xaa)));
}

#[test]
fn unknown_complex_fallback_handles_unmatched_value_motif() {
    let l4 = l4(vec![motif(
        0,
        MotifKind::StructuralRoundTrip,
        MotifStatus::StructurallyClosed,
        Some(addr(1)),
    )]);

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::UnknownComplexFlow);
    assert_eq!(intent.status, IntentStatus::UnknownComplex);
    assert_eq!(intent.primary_motifs, vec![0]);
}

#[test]
fn unknown_complex_fallback_handles_empty_motifs() {
    let l4 = l4(Vec::new());

    let intent = compose(&l4);

    assert_eq!(intent.kind, IntentKind::UnknownComplexFlow);
    assert_eq!(intent.status, IntentStatus::UnknownComplex);
    assert!(intent.primary_motifs.is_empty());
}
