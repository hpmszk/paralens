use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l3_structure::{AttributionContext, AuthorityStatus, ScopeId};
use paralens::l4_meaning::{
    ClaimConfidence, EdgeCoverage, L4Meaning, L4Quality, Motif, MotifKind, MotifProvenance,
    MotifStatus, SemanticAnnotations,
};
use paralens::l5_composition::{compose_intents, IntentKind};
use paralens::reconstruction::Movements;

const CLASSIFIER_VERSION: u32 = 42;

fn addr(last: u8) -> Address {
    let mut bytes = [0u8; 20];
    bytes[19] = last;
    Address::from(bytes)
}

fn vitalik() -> Address {
    "0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045"
        .parse()
        .expect("valid vitalik address")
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
        unsupported_reasons: Vec::new(),
    }
}

fn compose(l4: &L4Meaning, from: Address) -> paralens::l5_composition::Intent {
    compose_intents(l4, &attribution(from), &evidence(from), CLASSIFIER_VERSION)
        .into_iter()
        .next()
        .expect("one primary intent")
}

#[test]
fn meo_tax_sell_composes_taxed_sell_with_signer_actor() {
    let pool = "0x844ba1962721b2a76fc8b3ed5422dd05eb1ddd3d"
        .parse()
        .expect("valid pool address");
    let seller = vitalik();
    let l4 = l4(vec![
        motif(0, MotifKind::ProtocolSwap, MotifStatus::Proven, Some(pool)),
        motif(1, MotifKind::TaxExtraction, MotifStatus::Proven, Some(pool)),
        motif(
            2,
            MotifKind::ClosedValueFlow,
            MotifStatus::StructurallyClosed,
            Some(pool),
        ),
        motif(
            3,
            MotifKind::CyclicArbitrage,
            MotifStatus::StructurallyClosed,
            Some(pool),
        ),
        motif(
            4,
            MotifKind::IdentityUnwrap,
            MotifStatus::Proven,
            Some(pool),
        ),
    ]);

    let intent = compose(&l4, seller);

    assert_eq!(intent.kind, IntentKind::TaxedSell);
    assert_eq!(intent.actor, Some(seller));
    assert_eq!(intent.primary_motifs, vec![0, 1]);
    assert!(intent.secondary_motifs.contains(&3));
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
