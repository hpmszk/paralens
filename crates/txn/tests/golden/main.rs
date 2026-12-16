mod live_benchmarks;

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256};
use paralens_txn::l1_evidence::{Evidence, EvidenceTx};
use paralens_txn::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use paralens_txn::l4_meaning::{
    ClaimConfidence, EdgeCoverage, L4Meaning, L4Quality, Motif, MotifKind, MotifProvenance,
    MotifStatus, SemanticAnnotations,
};
use paralens_txn::l5_composition::{compose_intents, IntentKind};
use paralens_txn::reconstruction::Movements;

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
            MotifStatus::Candidate | MotifStatus::Refused => ClaimConfidence::Low,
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
            registry_snapshot_id: "golden".to_string(),
            detector_version: 1,
            detector_id: 1,
        },
        refusal_reasons: Vec::new(),
        mechanism: false,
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

fn evidence(from: Address) -> Evidence {
    Evidence {
        tx: EvidenceTx {
            hash: B256::ZERO,
            from,
            to: Some(addr(0x91)),
            chain_id: 1,
            block_number: 24_995_221,
        },
        movements: Movements::default(),
        frames: Vec::new(),
        logs: Vec::new(),
        non_value_events: Vec::new(),
        balance_diff: None,
    }
}

fn attribution(from: Address) -> AttributionContext {
    AttributionContext {
        tx_signer: from,
        tx_to: Some(addr(0x91)),
        gas_payer: from,
        account_sender: None,
        operator: None,
        paymaster: None,
        authority_subject: Some(from),
        authority_status: AuthorityStatus::TxSignerOnly,
        beneficiary_candidates: Vec::new(),
        operating_subject: None,
        tx_to_is_infrastructure: false,
        unsupported_reasons: Vec::new(),
    }
}

fn compose(l4: &L4Meaning, from: Address) -> paralens_txn::l5_composition::Intent {
    compose_intents(
        l4,
        &attribution(from),
        &evidence(from),
        CLASSIFIER_VERSION,
        None,
        false,
        0,
        None,
        false,
        0,
        false,
    )
    .into_iter()
    .next()
    .expect("one primary intent")
}

#[test]
fn mev_liquidation_arb_keeps_convergence_primary() {
    let bot = addr(0xb0);
    let l4 = l4(vec![
        motif(0, MotifKind::Liquidate, MotifStatus::Proven, Some(bot)),
        motif(
            1,
            MotifKind::StructuralRoundTrip,
            MotifStatus::StructurallyClosed,
            Some(bot),
        ),
        motif(
            2,
            MotifKind::CrossPoolPriceConvergence,
            MotifStatus::Proven,
            Some(bot),
        ),
        motif(3, MotifKind::IdentityUnwrap, MotifStatus::Proven, Some(bot)),
    ]);

    let intent = compose(&l4, bot);

    assert_eq!(intent.kind, IntentKind::LiquidationArbitrage);
    assert_eq!(intent.actor, Some(bot));
    assert_eq!(intent.primary_motifs, vec![0, 2]);
    assert!(intent.secondary_motifs.contains(&1));
}
