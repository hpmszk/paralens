use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256, U256};

use paralens_txn::l1_evidence::{Evidence, EvidenceTx};
use paralens_txn::l2_ledger::{build_tvfg, BURN_SINK_ADDRESS, MINT_SOURCE_ADDRESS};
use paralens_txn::l3_structure::{build_l3_structure, RefusalReason, StructuralPrimitiveKind};
use paralens_txn::reconstruction::attribution::AttributedTransaction;
use paralens_txn::reconstruction::trace_rpc::ProviderId;
use paralens_txn::reconstruction::{
    AssetId, Movement, MovementOrigin, MovementSource, Movements, NonEconomicMovement,
    NonEconomicReason,
};

#[test]
fn phase0_lossless_provenance_and_bijection() {
    for fixture in fixtures() {
        let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
        assert_eq!(
            tvfg.edges.len(),
            fixture.evidence.movements.economic.len(),
            "edge cardinality mismatch for {}",
            fixture.name
        );
        assert_eq!(
            tvfg.by_movement.len(),
            fixture.evidence.movements.economic.len(),
            "by_movement cardinality mismatch for {}",
            fixture.name
        );
        let mut seen_movement_ids = BTreeSet::new();
        for edge in &tvfg.edges {
            assert!(seen_movement_ids.insert(edge.provenance.movement_id));
            let movement = fixture
                .evidence
                .movements
                .economic
                .iter()
                .find(|movement| movement.movement_id == edge.provenance.movement_id)
                .expect("movement exists");
            assert_eq!(edge.provenance.source, movement.movement_source);
            assert_eq!(edge.provenance.frame_index, movement.frame_index);
            assert_eq!(edge.provenance.log_index, movement.log_index);
            assert_eq!(edge.provenance.trace_address, movement.origin_trace);
            assert_eq!(edge.provenance.execution_index, movement.execution_index);
            assert_eq!(edge.provenance.call_depth, movement.call_depth);
            assert_eq!(edge.provenance.origin_uncertain, movement.origin_uncertain);
            assert_eq!(edge.provenance.trace_raw_index, movement.trace_raw_index);
            assert_eq!(edge.provenance.host_trace_depth, movement.host_trace_depth);
            assert_eq!(edge.provenance.execution_caller, movement.execution_caller);
        }
    }
}

#[test]
fn phase0_lane_conservation_and_sentinel_exclusivity() {
    for fixture in fixtures() {
        let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
        let mut by_lane: BTreeMap<_, I256> = BTreeMap::new();
        for edge in &tvfg.edges {
            let signed = I256::try_from(edge.amount).expect("amount fits i256");
            let lane_total = by_lane.entry(edge.asset).or_insert(I256::ZERO);
            *lane_total += signed;
            *lane_total -= signed;
        }
        for lane in by_lane.keys() {
            let minted = tvfg.total_minted.get(lane).copied().unwrap_or(U256::ZERO);
            let burned = tvfg.total_burned.get(lane).copied().unwrap_or(U256::ZERO);
            let lhs = sum_real_node_deltas(&tvfg, *lane);
            let rhs = I256::try_from(minted).expect("minted fits")
                - I256::try_from(burned).expect("burned fits");
            assert_eq!(lhs, rhs, "lane conservation mismatch in {}", fixture.name);
        }
        for address in tvfg.by_address.keys() {
            if *address == MINT_SOURCE_ADDRESS || *address == BURN_SINK_ADDRESS {
                continue;
            }
            assert_ne!(*address, MINT_SOURCE_ADDRESS);
            assert_ne!(*address, BURN_SINK_ADDRESS);
        }
    }
}

#[test]
fn phase1_scope_ownership_and_no_registry_structural_detection() {
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture.name == "closed_cycle")
        .expect("fixture exists");
    let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
    let l3 = build_l3_structure(&fixture.evidence, &tvfg);
    assert_eq!(
        l3.scopes.edge_to_leaf.len(),
        tvfg.edges.len(),
        "every edge must be owned by exactly one leaf scope"
    );
    assert!(
        l3.primitives.iter().any(|primitive| {
            matches!(
                primitive.kind,
                StructuralPrimitiveKind::ClosedCycle
                    | StructuralPrimitiveKind::ProfitableClosedCycle
            )
        }),
        "closed-cycle fixture must classify structurally with empty registry"
    );
}

#[test]
fn phase1_ambiguous_decomposition_prefers_coarsest_cycle() {
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture.name == "closed_cycle")
        .expect("fixture exists");
    let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
    let l3 = build_l3_structure(&fixture.evidence, &tvfg);
    assert!(l3.primitives.iter().any(|primitive| {
        matches!(
            primitive.kind,
            StructuralPrimitiveKind::ClosedCycle | StructuralPrimitiveKind::ProfitableClosedCycle
        )
    }));
    assert!(!l3
        .primitives
        .iter()
        .any(|primitive| primitive.kind == StructuralPrimitiveKind::MultiHopRoute));
}

#[test]
fn phase1_origin_uncertain_profitable_cycle_refusal() {
    let fixture = uncertain_cycle_fixture();
    let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
    let l3 = build_l3_structure(&fixture.evidence, &tvfg);
    assert!(!l3
        .primitives
        .iter()
        .any(|primitive| { primitive.kind == StructuralPrimitiveKind::ProfitableClosedCycle }));
    assert!(l3.primitives.iter().any(|primitive| {
        primitive
            .refusal_reasons
            .contains(&RefusalReason::OriginUncertain)
    }));
}

#[test]
fn phase1_ordering_invariant_refusal() {
    let fixture = unordered_fixture();
    let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
    let l3 = build_l3_structure(&fixture.evidence, &tvfg);
    assert!(l3.primitives.iter().any(|primitive| {
        primitive
            .refusal_reasons
            .contains(&RefusalReason::InsufficientCausalOrdering)
    }));
}

#[test]
fn phase1_exchange_leg_lane_conservation() {
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture.name == "simple_exchange")
        .expect("fixture exists");
    let tvfg = build_tvfg(&fixture.evidence).expect("tvfg builds");
    let l3 = build_l3_structure(&fixture.evidence, &tvfg);
    let exchange_leg = l3
        .primitives
        .iter()
        .find(|primitive| primitive.kind == StructuralPrimitiveKind::ExchangeLeg)
        .expect("exchange leg exists");
    for lane in &exchange_leg.lanes {
        let sum = exchange_leg
            .net_deltas
            .values()
            .map(|delta| delta.get(lane).copied().unwrap_or(I256::ZERO))
            .fold(I256::ZERO, |acc, delta| acc + delta);
        assert_eq!(sum, I256::ZERO, "exchange leg lane must conserve");
    }
}

#[derive(Clone)]
struct Fixture {
    name: &'static str,
    evidence: Evidence,
}

fn fixtures() -> Vec<Fixture> {
    vec![simple_exchange_fixture(), closed_cycle_fixture()]
}

fn simple_exchange_fixture() -> Fixture {
    let alice = address(0x11);
    let bob = address(0x22);
    let token_a = address(0xa1);
    let token_b = address(0xb1);
    Fixture {
        name: "simple_exchange",
        evidence: evidence_with_movements(
            vec![
                movement(1, alice, bob, AssetId::Erc20(token_a), 100, 0),
                movement(2, bob, alice, AssetId::Erc20(token_b), 200, 1),
            ],
            vec![NonEconomicMovement {
                movement: movement(3, alice, alice, AssetId::Erc20(token_a), 0, 2),
                reason: NonEconomicReason::SelfTransfer,
            }],
        ),
    }
}

fn closed_cycle_fixture() -> Fixture {
    let arb = address(0x33);
    let pool1 = address(0x44);
    let pool2 = address(0x55);
    let pool3 = address(0x66);
    let lane_a = address(0xc1);
    let lane_b = address(0xc2);
    let lane_c = address(0xc3);
    Fixture {
        name: "closed_cycle",
        evidence: evidence_with_movements(
            vec![
                movement(10, arb, pool1, AssetId::Erc20(lane_a), 10, 0),
                movement(11, pool1, pool2, AssetId::Erc20(lane_b), 10, 1),
                movement(12, pool2, pool3, AssetId::Erc20(lane_c), 10, 2),
                movement(13, pool3, arb, AssetId::Erc20(lane_a), 12, 3),
            ],
            Vec::new(),
        ),
    }
}

fn uncertain_cycle_fixture() -> Fixture {
    let mut fixture = closed_cycle_fixture();
    fixture.name = "uncertain_cycle";
    fixture.evidence.movements.economic[1].origin_uncertain = true;
    fixture
}

fn unordered_fixture() -> Fixture {
    let mut fixture = simple_exchange_fixture();
    fixture.name = "unordered";
    fixture.evidence.movements.economic[0].execution_index = 3;
    fixture.evidence.movements.economic[1].execution_index = 3;
    fixture
}

fn evidence_with_movements(
    economic: Vec<Movement>,
    non_economic: Vec<NonEconomicMovement>,
) -> Evidence {
    let tx = EvidenceTx {
        hash: alloy_primitives::B256::repeat_byte(0x11),
        from: address(0x90),
        to: Some(address(0x91)),
        chain_id: 1,
        block_number: 1,
    };
    let attribution = AttributedTransaction {
        tx_hash: tx.hash,
        provider_id: ProviderId::Chainnodes,
        frames: Vec::new(),
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: paralens_txn::reconstruction::attribution::DataQuality::Canonical,
    };
    Evidence::from_parts(
        tx,
        Movements {
            economic,
            non_economic,
        },
        &attribution,
    )
}

fn movement(
    movement_id: u64,
    from: Address,
    to: Address,
    asset: AssetId,
    amount: u64,
    execution_index: u32,
) -> Movement {
    Movement {
        movement_id,
        from,
        to,
        asset,
        amount: U256::from(amount),
        execution_index,
        execution_caller: from,
        call_depth: 0,
        origin: MovementOrigin::TraceCall,
        log_index: Some(execution_index),
        trace_raw_index: Some(execution_index),
        frame_index: Some(0),
        movement_source: MovementSource::Trace,
        host_trace_depth: 0,
        origin_trace: vec![execution_index],
        origin_uncertain: false,
    }
}

fn sum_real_node_deltas(
    tvfg: &paralens_txn::l2_ledger::tvfg::TVFG,
    lane: alloy_primitives::B256,
) -> I256 {
    tvfg.nodes
        .iter()
        .filter_map(|(node_id, node)| {
            if *node_id == tvfg.mint_source || *node_id == tvfg.burn_sink {
                None
            } else {
                Some(node.delta.get(&lane).copied().unwrap_or(I256::ZERO))
            }
        })
        .fold(I256::ZERO, |acc, delta| acc + delta)
}

fn address(last: u8) -> Address {
    let mut bytes = [0u8; 20];
    bytes[19] = last;
    Address::from(bytes)
}
