//! Registry-backed L4 semantic annotation and motif enrichment.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;

use crate::l1_evidence::{Evidence, EvidenceRef};
use crate::l2_ledger::tvfg::{EdgeId, TVFG};
use crate::l3_structure::{L3Structure, ScopeId};
use crate::l4_meaning::motif::{
    ClaimConfidence, Motif, MotifId, MotifKind, MotifProvenance, MotifStatus,
};
use crate::reconstruction::{AssetId, Movement};
use crate::registry::{
    ContractRole, EventFieldSchema, EventSemantic, FieldLocation, RegistryConfidence,
    RegistryConflict, RegistryEvidenceRef, RegistryResolver, SelectorSemantic, SemanticField,
};

/// Registry-backed semantic annotations over L1/L2/L3 targets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SemanticAnnotations {
    pub contracts: BTreeMap<Address, Vec<RegistryEvidenceRef>>,
    pub events: BTreeMap<u32, Vec<RegistryEvidenceRef>>,
    pub frames: BTreeMap<usize, Vec<RegistryEvidenceRef>>,
    pub assets: BTreeMap<EdgeId, Vec<RegistryEvidenceRef>>,
    pub edges: BTreeMap<EdgeId, Vec<RegistryEvidenceRef>>,
    pub conflicts: Vec<RegistryConflict>,
}

/// Registry-backed semantic scope attached to an L3 structural scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticScope {
    pub scope_id: ScopeId,
    pub kind: SemanticScopeKind,
    pub registry_evidence: Vec<RegistryEvidenceRef>,
    pub evidence: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SemanticScopeKind {
    SingleUserOperation {
        sender: Address,
        paymaster: Option<Address>,
    },
    MultiUserOperationUnsupported,
    RouterCall {
        router: Address,
    },
    MulticallItem {
        aggregator: Address,
        item_index: u32,
    },
    ProtocolEventGroup {
        protocol: String,
        action_event_log: u32,
    },
    FlashLoanEnvelopeCandidate {
        provider: Address,
    },
    CallbackSettlement {
        callback: Address,
    },
    BridgeLocal {
        bridge: Address,
    },
}

/// Build semantic annotations from concrete evidence. Empty evidence means
/// structural-only backcompat mode.
#[must_use]
pub fn build_semantic_annotations(
    evidence: Option<&Evidence>,
    tvfg: &TVFG,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block_number: u64,
) -> SemanticAnnotations {
    let mut annotations = SemanticAnnotations::default();

    for node in tvfg.nodes.values() {
        let evidence_refs = resolver.resolve_contract(chain_id, node.address, block_number);
        if !evidence_refs.is_empty() {
            annotations.contracts.insert(node.address, evidence_refs);
        }
    }

    let Some(evidence) = evidence else {
        return annotations;
    };

    for frame in &evidence.frames {
        if let Some(target) = frame.to {
            let contract_evidence = resolver.resolve_contract(chain_id, target, block_number);
            if !contract_evidence.is_empty() {
                annotations
                    .contracts
                    .entry(target)
                    .or_default()
                    .extend(contract_evidence);
                annotations
                    .contracts
                    .get_mut(&target)
                    .expect("inserted")
                    .sort();
                annotations
                    .contracts
                    .get_mut(&target)
                    .expect("inserted")
                    .dedup();
            }
        }
        let selector_evidence = resolver.resolve_selector(chain_id, frame, block_number);
        if !selector_evidence.is_empty() {
            annotations
                .frames
                .insert(frame.frame_index, selector_evidence);
        }
    }

    for log in &evidence.logs {
        let contract_evidence = resolver.resolve_contract(chain_id, log.address, block_number);
        if !contract_evidence.is_empty() {
            annotations
                .contracts
                .entry(log.address)
                .or_default()
                .extend(contract_evidence);
            annotations
                .contracts
                .get_mut(&log.address)
                .expect("inserted")
                .sort();
            annotations
                .contracts
                .get_mut(&log.address)
                .expect("inserted")
                .dedup();
        }
        let event_evidence = resolver.resolve_event(chain_id, log, block_number);
        if !event_evidence.is_empty() {
            annotations.events.insert(log.log_index, event_evidence);
        }
        let pool_composition = resolver.resolve_pool_composition_event(chain_id, log, block_number);
        if !pool_composition.is_empty() {
            annotations
                .events
                .entry(log.log_index)
                .or_default()
                .extend(pool_composition);
            annotations
                .events
                .get_mut(&log.log_index)
                .expect("inserted")
                .sort();
            annotations
                .events
                .get_mut(&log.log_index)
                .expect("inserted")
                .dedup();
        }
    }

    let movements_by_id: BTreeMap<u64, &Movement> = evidence
        .movements
        .economic
        .iter()
        .map(|movement| (movement.movement_id, movement))
        .collect();

    for edge in &tvfg.edges {
        let mut refs = Vec::new();
        if let Some(log_index) = edge.provenance.log_index {
            refs.extend(
                annotations
                    .events
                    .get(&log_index)
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        if let Some(frame_index) = edge.provenance.frame_index {
            refs.extend(
                annotations
                    .frames
                    .get(&frame_index)
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        if let Some(movement) = movements_by_id.get(&edge.provenance.movement_id) {
            let asset_refs = resolver.resolve_asset(chain_id, movement.asset, block_number);
            if !asset_refs.is_empty() {
                annotations.assets.insert(edge.id, asset_refs.clone());
                refs.extend(asset_refs);
            }
        }
        refs.sort();
        refs.dedup();
        if !refs.is_empty() {
            annotations.edges.insert(edge.id, refs);
        }
    }

    annotations
}

/// Build semantic scopes from resolved annotations.
#[must_use]
pub fn build_semantic_scopes(
    evidence: Option<&Evidence>,
    tvfg: &TVFG,
    structure: &L3Structure,
    annotations: &SemanticAnnotations,
    resolver: &dyn RegistryResolver,
) -> BTreeMap<ScopeId, Vec<SemanticScope>> {
    let mut by_scope: BTreeMap<ScopeId, Vec<SemanticScope>> = BTreeMap::new();
    let Some(evidence) = evidence else {
        return by_scope;
    };

    for frame in &evidence.frames {
        let Some(target) = frame.to else {
            continue;
        };
        let Some(refs) = annotations.frames.get(&frame.frame_index) else {
            continue;
        };
        let is_router = annotations
            .contracts
            .get(&target)
            .into_iter()
            .flatten()
            .any(|reference| resolver.contract_role(reference) == Some(ContractRole::Router));
        let selector_semantics: BTreeSet<_> = refs
            .iter()
            .filter_map(|reference| resolver.selector_semantic(reference))
            .collect();
        let scope_id = scope_for_frame(structure, tvfg, frame.frame_index);
        if is_router
            || selector_semantics.contains(&SelectorSemantic::Swap)
            || selector_semantics.contains(&SelectorSemantic::UniversalRouterExecute)
        {
            by_scope.entry(scope_id).or_default().push(SemanticScope {
                scope_id,
                kind: SemanticScopeKind::RouterCall { router: target },
                registry_evidence: refs.clone(),
                evidence: vec![EvidenceRef::Frame(frame.frame_index)],
            });
        } else if selector_semantics.contains(&SelectorSemantic::Multicall) {
            by_scope.entry(scope_id).or_default().push(SemanticScope {
                scope_id,
                kind: SemanticScopeKind::MulticallItem {
                    aggregator: target,
                    item_index: 0,
                },
                registry_evidence: refs.clone(),
                evidence: vec![EvidenceRef::Frame(frame.frame_index)],
            });
        } else if selector_semantics.contains(&SelectorSemantic::CallbackSettlement) {
            by_scope.entry(scope_id).or_default().push(SemanticScope {
                scope_id,
                kind: SemanticScopeKind::CallbackSettlement { callback: target },
                registry_evidence: refs.clone(),
                evidence: vec![EvidenceRef::Frame(frame.frame_index)],
            });
        }
    }

    for log in &evidence.logs {
        let Some(refs) = annotations.events.get(&log.log_index) else {
            continue;
        };
        let scope_id = scope_for_log(structure, tvfg, log.log_index);
        for reference in refs {
            let Some(semantic) = resolver.event_semantic(reference) else {
                continue;
            };
            let evidence_refs = vec![
                EvidenceRef::Log(log.log_index),
                EvidenceRef::Frame(log.frame_index),
            ];
            match semantic {
                EventSemantic::UserOperation => {
                    let Some(sender) = log.topics.get(2).map(topic_address) else {
                        continue;
                    };
                    let paymaster = log
                        .topics
                        .get(3)
                        .map(topic_address)
                        .filter(|address| !address.is_zero());
                    by_scope.entry(scope_id).or_default().push(SemanticScope {
                        scope_id,
                        kind: SemanticScopeKind::SingleUserOperation { sender, paymaster },
                        registry_evidence: vec![reference.clone()],
                        evidence: evidence_refs,
                    });
                }
                EventSemantic::FlashLoan => {
                    by_scope.entry(scope_id).or_default().push(SemanticScope {
                        scope_id,
                        kind: SemanticScopeKind::FlashLoanEnvelopeCandidate {
                            provider: log.address,
                        },
                        registry_evidence: vec![reference.clone()],
                        evidence: evidence_refs,
                    });
                }
                EventSemantic::BridgeDepositLocal | EventSemantic::BridgeWithdrawLocal => {
                    by_scope.entry(scope_id).or_default().push(SemanticScope {
                        scope_id,
                        kind: SemanticScopeKind::BridgeLocal {
                            bridge: log.address,
                        },
                        registry_evidence: vec![reference.clone()],
                        evidence: evidence_refs,
                    });
                }
                EventSemantic::WalletTaxSent => {
                    println!("EventSemantic::WalletTaxSent: {:?}", reference);
                    if let Some(protocol) = resolver.protocol(reference) {
                        by_scope.entry(scope_id).or_default().push(SemanticScope {
                            scope_id,
                            kind: SemanticScopeKind::ProtocolEventGroup {
                                protocol,
                                action_event_log: log.log_index,
                            },
                            registry_evidence: vec![reference.clone()],
                            evidence: evidence_refs,
                        });
                    }
                }
                EventSemantic::Swap
                | EventSemantic::Deposit
                | EventSemantic::Withdraw
                | EventSemantic::Borrow
                | EventSemantic::Repay
                | EventSemantic::Liquidation
                | EventSemantic::AddLiquidity
                | EventSemantic::RemoveLiquidity
                | EventSemantic::OrderPlacement
                | EventSemantic::NftSale => {
                    if let Some(protocol) = resolver.protocol(reference) {
                        by_scope.entry(scope_id).or_default().push(SemanticScope {
                            scope_id,
                            kind: SemanticScopeKind::ProtocolEventGroup {
                                protocol,
                                action_event_log: log.log_index,
                            },
                            registry_evidence: vec![reference.clone()],
                            evidence: evidence_refs,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    for scopes in by_scope.values_mut() {
        scopes.sort_by_key(|scope| (scope.scope_id, format!("{:?}", scope.kind)));
        scopes.dedup();
    }
    by_scope
}

/// Upgrade structural motifs when registry evidence closes a protocol predicate.
pub fn apply_semantic_upgrades(
    motifs: &mut [Motif],
    structure: &L3Structure,
    annotations: &SemanticAnnotations,
    resolver: &dyn RegistryResolver,
) {
    for motif in motifs {
        let event_refs = motif_event_refs(motif, structure, annotations);
        match motif.kind {
            MotifKind::StructuralExchange => {
                if has_high_event_semantic(&event_refs, resolver, EventSemantic::Swap) {
                    motif.kind = MotifKind::ProtocolSwap;
                    motif.status = MotifStatus::Proven;
                    motif.registry_evidence = event_refs;
                }
            }
            MotifKind::StructuralSplitExchange => {
                if has_high_event_semantic(&event_refs, resolver, EventSemantic::Swap) {
                    motif.kind = MotifKind::ProtocolSplitSwap;
                    motif.status = MotifStatus::Proven;
                    motif.registry_evidence = event_refs;
                }
            }
            MotifKind::StructuralMultiHopExchange => {
                if has_high_event_semantic(&event_refs, resolver, EventSemantic::Swap) {
                    motif.kind = MotifKind::ProtocolMultiHopExchange;
                    motif.status = MotifStatus::Proven;
                    motif.registry_evidence = event_refs;
                }
            }
            MotifKind::CrossPoolPriceConvergence => {
                if has_high_event_semantic(&event_refs, resolver, EventSemantic::Swap) {
                    motif.status = MotifStatus::Proven;
                    motif.registry_evidence = event_refs;
                }
            }
            MotifKind::StructuralRoundTrip => {
                if has_high_event_semantic(&event_refs, resolver, EventSemantic::FlashLoan) {
                    motif.kind = MotifKind::FlashLoan;
                    motif.status = MotifStatus::Proven;
                    motif.registry_evidence = event_refs;
                }
            }
            _ => {}
        }
    }
}

/// Emit registry-backed non-structural motifs for semantic logs/selectors.
#[must_use]
pub fn semantic_motifs(
    evidence: Option<&Evidence>,
    structure: &L3Structure,
    tvfg: &TVFG,
    annotations: &SemanticAnnotations,
    resolver: &dyn RegistryResolver,
    registry_snapshot_id: &str,
    motif_id_base: MotifId,
    existing: &[Motif],
) -> Vec<Motif> {
    let Some(evidence) = evidence else {
        return Vec::new();
    };
    let mut motifs = Vec::new();
    let mut next_id = motif_id_base;
    let movements_by_id: BTreeMap<u64, &Movement> = evidence
        .movements
        .economic
        .iter()
        .map(|movement| (movement.movement_id, movement))
        .collect();

    for log in &evidence.logs {
        let Some(refs) = annotations.events.get(&log.log_index) else {
            continue;
        };
        let Some((kind, refs, status, confidence, schema)) = event_motif_kind(log, refs, resolver)
        else {
            continue;
        };
        // Dedup: a structural motif may already have been upgraded to this same
        // kind by `apply_semantic_upgrades` citing the same registry event (e.g.,
        // a `RoundTripEnvelope` upgraded to `FlashLoan` from this log). Emitting a
        // standalone semantic motif for the same event would double-count it.
        let already_present = existing.iter().any(|motif| {
            motif.kind == kind
                && motif
                    .registry_evidence
                    .iter()
                    .any(|evidence_ref| refs.contains(evidence_ref))
        });
        if already_present {
            continue;
        }
        let bound_edges = bind_semantic_motif_edges(kind, log, tvfg, &movements_by_id, schema);
        motifs.push(Motif {
            id: next_id,
            kind,
            status,
            confidence,
            scope_id: scope_for_log(structure, tvfg, log.log_index),
            actor: bound_edges.actor,
            counterparties: bound_edges.counterparties,
            input_edges: bound_edges.input_edges,
            output_edges: bound_edges.output_edges,
            fee_edges: Vec::new(),
            envelope_shared_edges: Vec::new(),
            residual_edges: Vec::new(),
            non_value_events: evidence
                .non_value_events
                .iter()
                .filter(|event| event.log_index == log.log_index)
                .map(|event| event.id)
                .collect(),
            structural_primitives: Vec::new(),
            registry_evidence: refs,
            evidence: vec![
                EvidenceRef::Log(log.log_index),
                EvidenceRef::Frame(log.frame_index),
            ],
            provenance: MotifProvenance {
                registry_snapshot_id: registry_snapshot_id.to_string(),
                detector_version: 1,
                detector_id: 10_000,
            },
            refusal_reasons: Vec::new(),
            mechanism: false,
        });
        next_id = next_id.saturating_add(1);
    }

    for frame in &evidence.frames {
        let Some(refs) = annotations.frames.get(&frame.frame_index) else {
            continue;
        };
        if !refs.iter().any(|reference| {
            resolver.selector_semantic(reference) == Some(SelectorSemantic::Permit)
        }) {
            continue;
        }
        motifs.push(Motif {
            id: next_id,
            kind: MotifKind::Permit,
            status: MotifStatus::Candidate,
            confidence: ClaimConfidence::Low,
            scope_id: scope_for_frame(structure, tvfg, frame.frame_index),
            actor: Some(frame.from),
            counterparties: frame.to.into_iter().collect(),
            input_edges: Vec::new(),
            output_edges: Vec::new(),
            fee_edges: Vec::new(),
            envelope_shared_edges: Vec::new(),
            residual_edges: Vec::new(),
            non_value_events: Vec::new(),
            structural_primitives: Vec::new(),
            registry_evidence: refs.clone(),
            evidence: vec![EvidenceRef::Frame(frame.frame_index)],
            provenance: MotifProvenance {
                registry_snapshot_id: registry_snapshot_id.to_string(),
                detector_version: 1,
                detector_id: 10_001,
            },
            refusal_reasons: Vec::new(),
            mechanism: false,
        });
        next_id = next_id.saturating_add(1);
    }

    motifs
}

#[derive(Debug, Default)]
struct BoundSemanticEdges {
    actor: Option<Address>,
    counterparties: Vec<Address>,
    input_edges: Vec<EdgeId>,
    output_edges: Vec<EdgeId>,
}

fn bind_semantic_motif_edges(
    kind: MotifKind,
    log: &crate::reconstruction::attribution::AttributedLog,
    tvfg: &TVFG,
    movements_by_id: &BTreeMap<u64, &Movement>,
    schema: Option<&EventFieldSchema>,
) -> BoundSemanticEdges {
    match kind {
        MotifKind::Liquidate => bind_liquidation_edges(log, tvfg, movements_by_id, schema),
        MotifKind::Borrow => bind_single_asset_event_edges(
            log,
            tvfg,
            movements_by_id,
            SingleAssetFlow::Output,
            schema,
            &[2],
        )
        .unwrap_or_default(),
        MotifKind::Repay => bind_single_asset_event_edges(
            log,
            tvfg,
            movements_by_id,
            SingleAssetFlow::Input,
            schema,
            &[3, 2],
        )
        .unwrap_or_default(),
        MotifKind::LendingDeposit => bind_single_asset_event_edges(
            log,
            tvfg,
            movements_by_id,
            SingleAssetFlow::Input,
            schema,
            &[2],
        )
        .unwrap_or_default(),
        MotifKind::LendingWithdraw => bind_single_asset_event_edges(
            log,
            tvfg,
            movements_by_id,
            SingleAssetFlow::Output,
            schema,
            &[3, 2],
        )
        .unwrap_or_default(),
        MotifKind::LiquidityAdd | MotifKind::LiquidityRemove => {
            bind_liquidity_event_edges(log, schema, movements_by_id)
        }
        MotifKind::DexLimitOrderPlacement => bind_order_placement_edges(log, schema),
        _ => BoundSemanticEdges::default(),
    }
}

/// Bind the actor for a DEX limit/intent order placement (e.g. CoW EthFlow
/// `OrderPlacement`). The order `sender` is the placing EOA: take it from the
/// schema `User` field, falling back to the indexed topic1 (`sender`). The
/// escrow outflow itself stays a residual `LinearTransfer` consumed by the L5
/// compound rule.
fn bind_order_placement_edges(
    log: &crate::reconstruction::attribution::AttributedLog,
    schema: Option<&EventFieldSchema>,
) -> BoundSemanticEdges {
    let actor = schema
        .and_then(|s| schema_field_address(log, s, SemanticField::User))
        .or_else(|| log.topics.get(1).map(topic_address));
    BoundSemanticEdges {
        actor,
        counterparties: vec![log.address],
        ..BoundSemanticEdges::default()
    }
}

fn bind_liquidity_event_edges(
    log: &crate::reconstruction::attribution::AttributedLog,
    schema: Option<&EventFieldSchema>,
    movements_by_id: &BTreeMap<u64, &Movement>,
) -> BoundSemanticEdges {
    let actor = schema
        .and_then(|s| schema_field_address(log, s, SemanticField::User))
        .or_else(|| schema.and_then(|s| schema_field_address(log, s, SemanticField::Sender)))
        .or_else(|| infer_liquidity_actor_from_movements(log, movements_by_id))
        .or_else(|| log.topics.get(1).map(topic_address));

    BoundSemanticEdges {
        actor,
        counterparties: vec![log.address],
        ..BoundSemanticEdges::default()
    }
}

fn infer_liquidity_actor_from_movements(
    log: &crate::reconstruction::attribution::AttributedLog,
    movements_by_id: &BTreeMap<u64, &Movement>,
) -> Option<Address> {
    let pool = log.address;
    let at_log: BTreeSet<Address> = movements_by_id
        .values()
        .filter(|movement| movement.log_index == Some(log.log_index) && movement.to == pool)
        .map(|movement| movement.from)
        .collect();
    if at_log.len() == 1 {
        return at_log.into_iter().next();
    }

    let inbound: BTreeSet<Address> = movements_by_id
        .values()
        .filter(|movement| movement.to == pool)
        .map(|movement| movement.from)
        .collect();
    if inbound.len() == 1 {
        inbound.into_iter().next()
    } else {
        None
    }
}

fn bind_liquidation_edges(
    log: &crate::reconstruction::attribution::AttributedLog,
    tvfg: &TVFG,
    movements_by_id: &BTreeMap<u64, &Movement>,
    schema: Option<&EventFieldSchema>,
) -> BoundSemanticEdges {
    let (collateral_asset, debt_asset, borrower, liquidator) = if let Some(schema) = schema {
        let Some(collateral_asset) = schema_field_address(log, schema, SemanticField::Collateral)
        else {
            return BoundSemanticEdges::default();
        };
        let Some(debt_asset) = schema_field_address(log, schema, SemanticField::Debt) else {
            return BoundSemanticEdges::default();
        };
        let borrower = schema_field_address(log, schema, SemanticField::Borrower)
            .or_else(|| schema_field_address(log, schema, SemanticField::User));
        let Some(liquidator) = schema_field_address(log, schema, SemanticField::Liquidator) else {
            return BoundSemanticEdges::default();
        };
        (collateral_asset, debt_asset, borrower, liquidator)
    } else {
        let Some(collateral_asset) = log.topics.get(1).map(topic_address) else {
            return BoundSemanticEdges::default();
        };
        let Some(debt_asset) = log.topics.get(2).map(topic_address) else {
            return BoundSemanticEdges::default();
        };
        let borrower = log.topics.get(3).map(topic_address);
        let Some(liquidator) = data_word_address(&log.data, 2) else {
            return BoundSemanticEdges::default();
        };
        (collateral_asset, debt_asset, borrower, liquidator)
    };

    let input_edges = unique_event_edge(
        tvfg,
        movements_by_id,
        debt_asset,
        Some(liquidator),
        None,
        log.log_index,
    )
    .into_iter()
    .collect();
    let output_edges = unique_event_edge(
        tvfg,
        movements_by_id,
        collateral_asset,
        None,
        Some(liquidator),
        log.log_index,
    )
    .into_iter()
    .collect();

    let mut counterparties = vec![log.address];
    if let Some(borrower) = borrower {
        counterparties.push(borrower);
    }
    counterparties.sort();
    counterparties.dedup();

    BoundSemanticEdges {
        actor: Some(liquidator),
        counterparties,
        input_edges,
        output_edges,
    }
}

#[derive(Clone, Copy)]
enum SingleAssetFlow {
    Input,
    Output,
}

fn bind_single_asset_event_edges(
    log: &crate::reconstruction::attribution::AttributedLog,
    tvfg: &TVFG,
    movements_by_id: &BTreeMap<u64, &Movement>,
    flow: SingleAssetFlow,
    schema: Option<&EventFieldSchema>,
    legacy_actor_topics: &[usize],
) -> Option<BoundSemanticEdges> {
    // Resolve the actor independently of the asset: some lending events key by an
    // opaque market id and carry NO asset address (e.g. Morpho Blue
    // `Supply(id, caller, onBehalf, assets, shares)`), so the asset is `None` yet
    // the actor (onBehalf) is always present. Requiring the asset here would leave
    // the motif with `actor: None`, which breaks the L5 same-actor deposit rule and
    // degrades a plain supply/borrow to `Batch`.
    let (asset, actor) = if let Some(schema) = schema {
        let actor_fields = match flow {
            SingleAssetFlow::Input => [
                SemanticField::User,
                SemanticField::Sender,
                SemanticField::Borrower,
            ],
            SingleAssetFlow::Output => [
                SemanticField::User,
                SemanticField::Receiver,
                SemanticField::Borrower,
            ],
        };
        let actor = actor_fields
            .into_iter()
            .find_map(|field| schema_field_address(log, schema, field))?;
        let asset = schema_field_address(log, schema, SemanticField::Asset);
        (asset, actor)
    } else {
        // No schema: fall back to positional topics. Here topic1 is assumed to be
        // the asset, so both asset and actor are required (unchanged behavior).
        let asset = log.topics.get(1).map(topic_address)?;
        let actor = legacy_actor_topics
            .iter()
            .find_map(|topic| log.topics.get(*topic).map(topic_address))?;
        (Some(asset), actor)
    };

    // Bind the specific asset edge only when the asset is known. When it isn't
    // (asset-less event), the actor alone is enough — the mechanical token leg is
    // captured by its own `LinearTransfer` motif and stitched in by the L5 rule.
    let edge = asset.and_then(|asset| match flow {
        SingleAssetFlow::Input => unique_event_edge(
            tvfg,
            movements_by_id,
            asset,
            Some(actor),
            None,
            log.log_index,
        ),
        SingleAssetFlow::Output => unique_event_edge(
            tvfg,
            movements_by_id,
            asset,
            None,
            Some(actor),
            log.log_index,
        ),
    });

    let (input_edges, output_edges) = match (flow, edge) {
        (SingleAssetFlow::Input, Some(edge)) => (vec![edge], Vec::new()),
        (SingleAssetFlow::Output, Some(edge)) => (Vec::new(), vec![edge]),
        (_, None) => (Vec::new(), Vec::new()),
    };

    Some(BoundSemanticEdges {
        actor: Some(actor),
        counterparties: vec![log.address],
        input_edges,
        output_edges,
    })
}

fn schema_field_address(
    log: &crate::reconstruction::attribution::AttributedLog,
    schema: &EventFieldSchema,
    field: SemanticField,
) -> Option<Address> {
    schema
        .fields
        .get(&field)
        .and_then(|location| resolve_field_address(log, location))
}

fn resolve_field_address(
    log: &crate::reconstruction::attribution::AttributedLog,
    location: &FieldLocation,
) -> Option<Address> {
    match location {
        FieldLocation::Topic(index) => log.topics.get(*index as usize).map(topic_address),
        FieldLocation::Data => None,
        FieldLocation::DataWord(index) => data_word_address(&log.data, *index as usize),
        FieldLocation::DataOffset(offset) => {
            let start = *offset as usize;
            let end = start.checked_add(32)?;
            let word = log.data.get(start..end)?;
            Some(Address::from_slice(&word[12..32]))
        }
    }
}

fn unique_event_edge(
    tvfg: &TVFG,
    movements_by_id: &BTreeMap<u64, &Movement>,
    asset: Address,
    from: Option<Address>,
    to: Option<Address>,
    action_log_index: u32,
) -> Option<EdgeId> {
    let mut candidates: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|edge| !edge.mint && !edge.burn)
        .filter(|edge| edge_asset_address(edge.id, tvfg, movements_by_id) == Some(asset))
        .filter(|edge| {
            from.is_none_or(|address| tvfg.nodes[&edge.from].address == address)
                && to.is_none_or(|address| tvfg.nodes[&edge.to].address == address)
        })
        .filter(|edge| {
            edge.provenance
                .log_index
                .is_none_or(|index| index <= action_log_index)
        })
        .collect();

    candidates.sort_by_key(|edge| {
        (
            std::cmp::Reverse(edge.provenance.log_index.unwrap_or(0)),
            std::cmp::Reverse(edge.provenance.execution_index),
            edge.id,
        )
    });

    let best = candidates.first()?;
    let best_key = (
        best.provenance.log_index.unwrap_or(0),
        best.provenance.execution_index,
    );
    let tied = candidates
        .iter()
        .filter(|edge| {
            (
                edge.provenance.log_index.unwrap_or(0),
                edge.provenance.execution_index,
            ) == best_key
        })
        .count();
    if tied == 1 {
        Some(best.id)
    } else {
        None
    }
}

fn edge_asset_address(
    edge_id: EdgeId,
    tvfg: &TVFG,
    movements_by_id: &BTreeMap<u64, &Movement>,
) -> Option<Address> {
    let edge = tvfg.edges.get(edge_id as usize)?;
    let movement = movements_by_id.get(&edge.provenance.movement_id)?;
    match movement.asset {
        AssetId::Erc20(address) => Some(address),
        _ => None,
    }
}

fn data_word_address(data: &[u8], word_index: usize) -> Option<Address> {
    let start = word_index.checked_mul(32)?;
    let end = start.checked_add(32)?;
    let word = data.get(start..end)?;
    Some(Address::from_slice(&word[12..32]))
}

fn motif_event_refs(
    motif: &Motif,
    structure: &L3Structure,
    annotations: &SemanticAnnotations,
) -> Vec<RegistryEvidenceRef> {
    let mut refs = Vec::new();
    for edge_id in motif
        .input_edges
        .iter()
        .chain(&motif.output_edges)
        .chain(&motif.envelope_shared_edges)
    {
        refs.extend(
            annotations
                .edges
                .get(edge_id)
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    if let Some(scope) = structure.scopes.scopes.get(&motif.scope_id) {
        for log_index in &scope.log_indices {
            refs.extend(
                annotations
                    .events
                    .get(log_index)
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

fn has_high_event_semantic(
    refs: &[RegistryEvidenceRef],
    resolver: &dyn RegistryResolver,
    semantic: EventSemantic,
) -> bool {
    refs.iter().any(|reference| {
        resolver.event_semantic(reference) == Some(semantic)
            && reference.confidence == RegistryConfidence::High
    })
}

fn event_motif_kind<'a>(
    log: &crate::reconstruction::attribution::AttributedLog,
    refs: &[RegistryEvidenceRef],
    resolver: &'a dyn RegistryResolver,
) -> Option<(
    MotifKind,
    Vec<RegistryEvidenceRef>,
    MotifStatus,
    ClaimConfidence,
    Option<&'a EventFieldSchema>,
)> {
    for desired in [
        EventSemantic::Approval,
        EventSemantic::ApprovalForAll,
        EventSemantic::Permit,
        EventSemantic::Deposit,
        EventSemantic::Withdraw,
        EventSemantic::Borrow,
        EventSemantic::Repay,
        EventSemantic::FlashLoan,
        EventSemantic::Liquidation,
        EventSemantic::WalletTaxSent,
        EventSemantic::AddLiquidity,
        EventSemantic::LoanRefinanced,
        EventSemantic::RemoveLiquidity,
        EventSemantic::BridgeDepositLocal,
        EventSemantic::BridgeWithdrawLocal,
        EventSemantic::NftSale,
        EventSemantic::OrderPlacement,
    ] {
        let matching: Vec<_> = refs
            .iter()
            .filter(|reference| resolver.event_semantic(reference) == Some(desired))
            .cloned()
            .collect();
        if matching.is_empty() {
            continue;
        }
        let high = matching
            .iter()
            .any(|reference| reference.confidence == RegistryConfidence::High);
        let status = if high {
            MotifStatus::Proven
        } else {
            MotifStatus::Candidate
        };
        let confidence = if high {
            ClaimConfidence::High
        } else {
            ClaimConfidence::Low
        };
        let protocol = matching
            .iter()
            .find_map(|reference| resolver.protocol(reference))
            .unwrap_or_default();
        let kind = match desired {
            EventSemantic::Approval => {
                if is_zero_approval_data(&log.data) {
                    MotifKind::ApprovalRevoke
                } else {
                    MotifKind::ApprovalGrant
                }
            }
            EventSemantic::ApprovalForAll => {
                if is_false_bool_data(&log.data) {
                    MotifKind::ApprovalRevoke
                } else {
                    MotifKind::ApprovalForAllGrant
                }
            }
            EventSemantic::Permit => MotifKind::Permit,
            EventSemantic::Deposit if protocol == "weth" => continue,
            EventSemantic::Withdraw if protocol == "weth" => MotifKind::IdentityUnwrap,
            EventSemantic::Deposit => MotifKind::LendingDeposit,
            EventSemantic::Withdraw => MotifKind::LendingWithdraw,
            EventSemantic::Borrow => MotifKind::Borrow,
            EventSemantic::Repay => MotifKind::Repay,
            EventSemantic::FlashLoan => MotifKind::FlashLoan,
            EventSemantic::LoanRefinanced => MotifKind::LoanRefinanced,
            EventSemantic::Liquidation => MotifKind::Liquidate,
            EventSemantic::AddLiquidity => modify_liquidity_kind(log),
            EventSemantic::RemoveLiquidity => MotifKind::LiquidityRemove,
            EventSemantic::BridgeDepositLocal => MotifKind::BridgeDepositLocal,
            EventSemantic::BridgeWithdrawLocal => MotifKind::BridgeWithdrawLocal,
            EventSemantic::NftSale => MotifKind::NftSale,
            EventSemantic::OrderPlacement => MotifKind::DexLimitOrderPlacement,
            _ => continue,
        };
        let schema = matching
            .iter()
            .find_map(|reference| resolver.event_field_schema(reference));
        return Some((kind, matching, status, confidence, schema));
    }
    None
}

/// `AddLiquidity`-semantic events are unambiguous adds for most protocols
/// (Uniswap V3 `Mint`, Curve `AddLiquidity`). Uniswap V4 emits a single
/// `ModifyLiquidity` event for both add and remove, distinguished by the sign of
/// the `liquidityDelta` field — decode it so V4 removals are not mislabeled as
/// adds. Any non-V4 add event keeps `LiquidityAdd`.
fn modify_liquidity_kind(log: &crate::reconstruction::attribution::AttributedLog) -> MotifKind {
    // keccak256("ModifyLiquidity(bytes32,address,int24,int24,int256,bytes32)")
    const MODIFY_LIQUIDITY_TOPIC0: [u8; 32] = [
        0xf2, 0x08, 0xf4, 0x91, 0x27, 0x82, 0xfd, 0x25, 0xc7, 0xf1, 0x14, 0xca, 0x37, 0x23, 0xa2,
        0xd5, 0xdd, 0x6f, 0x3b, 0xcc, 0x3a, 0xc8, 0xdb, 0x5a, 0xf6, 0x3b, 0xaa, 0x85, 0xf7, 0x11,
        0xd5, 0xec,
    ];
    let is_modify_liquidity = log
        .topics
        .first()
        .is_some_and(|topic0| topic0.as_slice() == MODIFY_LIQUIDITY_TOPIC0);
    if is_modify_liquidity && modify_liquidity_delta_is_negative(log) {
        MotifKind::LiquidityRemove
    } else {
        MotifKind::LiquidityAdd
    }
}

/// `ModifyLiquidity` non-indexed data layout (32-byte words): tickLower[0],
/// tickUpper[1], liquidityDelta[2], salt[3]. `liquidityDelta` is an `int256`, so
/// the high bit of its first byte (data offset 64) is the sign bit.
fn modify_liquidity_delta_is_negative(
    log: &crate::reconstruction::attribution::AttributedLog,
) -> bool {
    log.data.get(64).is_some_and(|byte| byte & 0x80 != 0)
}

fn is_zero_approval_data(data: &[u8]) -> bool {
    data.len() >= 32
        && data[data.len().saturating_sub(32)..]
            .iter()
            .all(|byte| *byte == 0)
}

/// Whether an ERC-20 `Approval` amount word is *effectively unlimited* — the
/// `type(uint256).max` / near-max sentinel that wallets use to grant a spender
/// unbounded allowance. This is the dangerous kind of approval most thefts ride
/// on, and the risk layer keys its "dangerous approval" rule on it.
///
/// The amount is the final 32-byte word of the log data (the non-indexed value).
/// We treat it as unlimited when it is `>= 2^255` — i.e. the most-significant
/// byte has its high bit set. That threshold cleanly separates the handful of
/// max-sentinel values (`2^256-1`, `2^255`, and the common near-max constants)
/// from any realistic transferable balance (even a whale moving `10^30` base
/// units sits around `2^100`, far below the cut). It never flags a bounded
/// approval, which is what keeps the downstream alert free of false positives.
#[must_use]
pub fn is_unlimited_approval_amount(data: &[u8]) -> bool {
    if data.len() < 32 {
        return false;
    }
    // High bit of the most-significant byte of the 32-byte amount word.
    data[data.len() - 32] & 0x80 != 0
}

fn is_false_bool_data(data: &[u8]) -> bool {
    is_zero_approval_data(data)
}

fn scope_for_log(structure: &L3Structure, tvfg: &TVFG, log_index: u32) -> ScopeId {
    if let Some(scope_id) = structure
        .scopes
        .scopes
        .values()
        .find(|scope| scope.log_indices.contains(&log_index))
        .map(|scope| scope.id)
    {
        return scope_id;
    }
    tvfg.edges
        .iter()
        .find(|edge| edge.provenance.log_index == Some(log_index))
        .and_then(|edge| structure.scopes.edge_to_leaf.get(&edge.id).copied())
        .unwrap_or(structure.scopes.root)
}

fn scope_for_frame(structure: &L3Structure, tvfg: &TVFG, frame_index: usize) -> ScopeId {
    tvfg.edges
        .iter()
        .find(|edge| edge.provenance.frame_index == Some(frame_index))
        .and_then(|edge| structure.scopes.edge_to_leaf.get(&edge.id).copied())
        .unwrap_or(structure.scopes.root)
}

fn topic_address(topic: &alloy_primitives::B256) -> Address {
    Address::from_slice(&topic.as_slice()[12..32])
}

#[cfg(test)]
mod approval_amount_tests {
    use super::is_unlimited_approval_amount;

    /// 32-byte big-endian word with `value` in the low 8 bytes.
    fn word(value: u64) -> Vec<u8> {
        let mut w = vec![0u8; 32];
        w[24..32].copy_from_slice(&value.to_be_bytes());
        w
    }

    #[test]
    fn max_uint256_is_unlimited() {
        assert!(is_unlimited_approval_amount(&[0xff; 32]));
    }

    #[test]
    fn two_pow_255_is_unlimited() {
        let mut w = vec![0u8; 32];
        w[0] = 0x80; // exactly 2^255
        assert!(is_unlimited_approval_amount(&w));
    }

    #[test]
    fn ordinary_large_amount_is_not_unlimited() {
        // 10^24 base units (a million 18-decimal tokens) ≈ 2^79.
        let big = alloy_primitives::U256::from(10u128).pow(alloy_primitives::U256::from(24u8));
        let w = big.to_be_bytes::<32>().to_vec();
        assert!(!is_unlimited_approval_amount(&w));
    }

    #[test]
    fn small_amount_is_not_unlimited() {
        assert!(!is_unlimited_approval_amount(&word(1)));
        assert!(!is_unlimited_approval_amount(&word(0)));
    }

    #[test]
    fn short_data_is_not_unlimited() {
        assert!(!is_unlimited_approval_amount(&[0xff; 16]));
        assert!(!is_unlimited_approval_amount(&[]));
    }
}
