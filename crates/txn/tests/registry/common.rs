use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use alloy_primitives::{Address, B256, I256, U256};
use paralens_txn::l1_evidence::EvidenceRef;
use paralens_txn::l2_ledger::tvfg::{AssetKind, Edge, EdgeProvenance, FlowStats, Node, TVFG};
use paralens_txn::l3_structure::{
    StructuralInvariant, StructuralPrimitive, StructuralPrimitiveKind,
};
use paralens_txn::reconstruction::attribution::{AttributedLog, CallType, ExecutionFrame};
use paralens_txn::reconstruction::MovementSource;
use paralens_txn::registry::*;

pub fn addr(last: u8) -> Address {
    let mut bytes = [0u8; 20];
    bytes[19] = last;
    Address::from(bytes)
}

pub fn b256(last: u8) -> B256 {
    B256::repeat_byte(last)
}

pub fn temp_yaml(name: &str, yaml: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "paralens_registry_{name}_{}_{}.yaml",
        std::process::id(),
        chrono_like_counter()
    ));
    std::fs::write(&path, yaml).expect("write temp registry yaml");
    path
}

pub fn sample_snapshot() -> RegistrySnapshot {
    let vault = addr(0xba);
    let router = addr(0x7a);
    let factory = addr(0xf1);
    RegistrySnapshot {
        id: String::new(),
        built_at_block: 100,
        contracts: vec![
            ContractEntry {
                id: 1,
                chain_id: 1,
                address: vault,
                protocol: "balancer_v2".to_string(),
                version: None,
                role: ContractRole::Vault,
                valid_from_block: 10,
                valid_to_block: None,
                source: RegistrySourceKind::Authoritative,
                confidence: RegistryConfidence::High,
                source_url: None,
                source_note: None,
            },
            ContractEntry {
                id: 2,
                chain_id: 1,
                address: router,
                protocol: "uniswap_v2".to_string(),
                version: None,
                role: ContractRole::Router,
                valid_from_block: 10,
                valid_to_block: Some(200),
                source: RegistrySourceKind::Authoritative,
                confidence: RegistryConfidence::High,
                source_url: None,
                source_note: None,
            },
        ],
        events: vec![EventEntry {
            id: 3,
            topic0: b256(0x0d),
            signature: "FlashLoan(address,address,uint256,uint256)".to_string(),
            protocol: "balancer_v2".to_string(),
            action: "FlashLoan".to_string(),
            semantic: EventSemantic::FlashLoan,
            schema: None,
            valid_emitter_roles: vec![ContractRole::Vault],
            source: RegistrySourceKind::Curated,
            confidence: RegistryConfidence::Medium,
            source_url: None,
            source_note: None,
        }],
        selectors: vec![SelectorEntry {
            id: 4,
            selector: [0x38, 0xed, 0x17, 0x39],
            signature: "swapExactTokensForTokens(uint256,uint256,address[],address,uint256)"
                .to_string(),
            protocol: "uniswap_v2".to_string(),
            action: "Swap".to_string(),
            semantic: SelectorSemantic::Swap,
            arg_schema: None,
            valid_target_roles: vec![ContractRole::Router],
            source: RegistrySourceKind::Curated,
            confidence: RegistryConfidence::Low,
            source_url: None,
            source_note: None,
        }],
        capabilities: Vec::new(),
        asset_relations: vec![AssetRelation {
            id: 5,
            chain_id: 1,
            asset: format!("native:{}", 1),
            relation: AssetRelationKind::NativeWrapper,
            protocol: Some("weth".to_string()),
            controller: Some(addr(0xc0)),
            underlying: vec![addr(0xc0).to_string()],
            valid_from_block: 0,
            valid_to_block: None,
            source: RegistrySourceKind::Curated,
            confidence: RegistryConfidence::High,
            source_url: None,
            source_note: None,
        }],
        factories: vec![FactoryEntry {
            id: 6,
            chain_id: 1,
            factory,
            protocol: "uniswap_v2".to_string(),
            version: None,
            child_role: ContractRole::Pool,
            child_codehash: Some(b256(0x96)),
            pool_created_event: Some(b256(0xaa)),
            child_token_extraction: ChildTokenExtraction::UniswapV2,
            source: RegistrySourceKind::Curated,
            confidence: RegistryConfidence::High,
            source_url: None,
            source_note: None,
        }],
        bridges: Vec::new(),
        aa_entrypoints: Vec::new(),
        fingerprints: vec![CodeHashFingerprint {
            id: 7,
            codehash: b256(0x96),
            role: ContractRole::Pool,
            protocol: Some("uniswap_v2".to_string()),
            source: RegistrySourceKind::Curated,
            confidence: RegistryConfidence::Medium,
            source_url: None,
            source_note: None,
        }],
    }
}

pub fn log(address: Address, topic0: B256) -> AttributedLog {
    AttributedLog {
        log_index: 0,
        frame_index: 0,
        address,
        topics: vec![topic0],
        data: Vec::new(),
    }
}

pub fn frame(to: Address, sighash: [u8; 4]) -> ExecutionFrame {
    ExecutionFrame {
        frame_index: 0,
        parent_index: None,
        trace_address: Vec::new(),
        child_ordinal: 0,
        depth: 0,
        call_type: CallType::Call,
        from: addr(0x01),
        to: Some(to),
        value: U256::ZERO,
        sighash: Some(sighash),
        gas_used: 0,
        error: None,
    }
}

#[allow(dead_code)]
pub fn round_trip_tvfg() -> (TVFG, StructuralPrimitive) {
    let provider = addr(0xba);
    let borrower = addr(0x22);
    let asset = b256(0xaa);
    let mut nodes = BTreeMap::new();
    nodes.insert(
        0,
        Node {
            id: 0,
            address: provider,
            delta: BTreeMap::new(),
            flow_stats: BTreeMap::new(),
            outbound: BTreeSet::from([0]),
            inbound: BTreeSet::from([1]),
        },
    );
    nodes.insert(
        1,
        Node {
            id: 1,
            address: borrower,
            delta: BTreeMap::new(),
            flow_stats: BTreeMap::<B256, FlowStats>::new(),
            outbound: BTreeSet::from([1]),
            inbound: BTreeSet::from([0]),
        },
    );
    let edges = vec![edge(0, 0, 1, asset, 0), edge(1, 1, 0, asset, 1)];
    let tvfg = TVFG {
        nodes,
        edges,
        by_address: BTreeMap::from([(provider, 0), (borrower, 1)]),
        by_movement: BTreeMap::new(),
        mint_source: 100,
        burn_sink: 101,
        total_minted: BTreeMap::new(),
        total_burned: BTreeMap::new(),
        builder_version: 1,
    };
    let primitive = StructuralPrimitive {
        id: 0,
        kind: StructuralPrimitiveKind::RoundTripEnvelope,
        scope_id: 0,
        actor: Some(borrower),
        participant_nodes: BTreeSet::from([0, 1]),
        lanes: BTreeSet::from([asset]),
        edge_ids: BTreeSet::from([0, 1]),
        ordered_edges: vec![0, 1],
        net_deltas: BTreeMap::from([
            (0, BTreeMap::from([(asset, I256::ZERO)])),
            (1, BTreeMap::from([(asset, I256::ZERO)])),
        ]),
        invariants: vec![StructuralInvariant::OrderedByExecutionIndex],
        evidence: vec![EvidenceRef::Edge(0), EvidenceRef::Edge(1)],
        refusal_reasons: Vec::new(),
        residual_reasons: Vec::new(),
    };
    (tvfg, primitive)
}

#[allow(dead_code)]
fn edge(id: u32, from: u32, to: u32, asset: B256, execution_index: u32) -> Edge {
    Edge {
        id,
        from,
        to,
        asset,
        asset_kind: AssetKind::Erc20,
        amount: U256::from(1_000u64),
        mint: false,
        burn: false,
        provenance: EdgeProvenance {
            movement_id: id as u64,
            source: MovementSource::Trace,
            frame_index: Some(0),
            log_index: Some(id),
            trace_address: vec![id],
            execution_index,
            call_depth: 1,
            origin_uncertain: false,
            emitter: None,
            storage_host: None,
            call_sighash: None,
            trace_raw_index: Some(id),
            host_trace_depth: 1,
            execution_caller: addr(0x01),
        },
    }
}

fn chrono_like_counter() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after unix epoch")
        .as_nanos()
}
