#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256, U256};
use tiny_keccak::{Hasher, Keccak};

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::{
    AssetKind, Edge, EdgeId, EdgeProvenance, FlowStats, Node, NodeId, TVFG,
};
use crate::reconstruction::{AssetId, Movement};

pub const MINT_SOURCE_ADDRESS: Address = Address::with_last_byte(1);
pub const BURN_SINK_ADDRESS: Address = Address::with_last_byte(2);
pub const TVFG_BUILDER_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum LedgerBuildError {
    #[error("movement id collision in by_movement: {0}")]
    DuplicateMovementId(u64),
    #[error("integer conversion overflow for movement id {0}")]
    SignedAmountOverflow(u64),
    #[error("delta overflow for movement id {0}")]
    DeltaOverflow(u64),
}

#[must_use]
pub fn build_tvfg(evidence: &Evidence) -> Result<TVFG, LedgerBuildError> {
    let economic = &evidence.movements.economic;
    let mut address_universe: BTreeSet<Address> = BTreeSet::new();
    address_universe.insert(MINT_SOURCE_ADDRESS);
    address_universe.insert(BURN_SINK_ADDRESS);
    for movement in economic {
        if movement.from != Address::ZERO {
            address_universe.insert(movement.from);
        }
        if movement.to != Address::ZERO {
            address_universe.insert(movement.to);
        }
    }

    let mut nodes = BTreeMap::new();
    let mut by_address = BTreeMap::new();
    for (index, address) in address_universe.into_iter().enumerate() {
        let id = index as NodeId;
        nodes.insert(
            id,
            Node {
                id,
                address,
                delta: BTreeMap::new(),
                flow_stats: BTreeMap::new(),
                outbound: BTreeSet::new(),
                inbound: BTreeSet::new(),
            },
        );
        by_address.insert(address, id);
    }

    let mint_source = by_address[&MINT_SOURCE_ADDRESS];
    let burn_sink = by_address[&BURN_SINK_ADDRESS];

    let mut edge_staging = Vec::with_capacity(economic.len());
    for movement in economic {
        let edge = edge_from_movement(
            movement,
            &by_address,
            evidence.tx.chain_id,
            mint_source,
            burn_sink,
        );
        edge_staging.push(edge);
    }

    edge_staging.sort_by_key(|edge| canonical_sort_key(edge, &nodes));

    let mut by_movement = BTreeMap::new();
    let mut edges = Vec::with_capacity(edge_staging.len());
    for (edge_id, mut edge) in edge_staging.into_iter().enumerate() {
        edge.id = edge_id as u32;
        if by_movement
            .insert(edge.provenance.movement_id, edge.id)
            .is_some()
        {
            return Err(LedgerBuildError::DuplicateMovementId(
                edge.provenance.movement_id,
            ));
        }
        nodes
            .get_mut(&edge.from)
            .expect("node exists")
            .outbound
            .insert(edge.id);
        nodes
            .get_mut(&edge.to)
            .expect("node exists")
            .inbound
            .insert(edge.id);
        edges.push(edge);
    }

    let mut total_minted = BTreeMap::new();
    let mut total_burned = BTreeMap::new();
    for edge in &edges {
        if edge.mint {
            let slot = total_minted.entry(edge.asset).or_insert(U256::ZERO);
            *slot = slot
                .checked_add(edge.amount)
                .ok_or(LedgerBuildError::DeltaOverflow(edge.provenance.movement_id))?;
        }
        if edge.burn {
            let slot = total_burned.entry(edge.asset).or_insert(U256::ZERO);
            *slot = slot
                .checked_add(edge.amount)
                .ok_or(LedgerBuildError::DeltaOverflow(edge.provenance.movement_id))?;
        }
    }

    for edge in &edges {
        let signed = I256::try_from(edge.amount)
            .map_err(|_| LedgerBuildError::SignedAmountOverflow(edge.provenance.movement_id))?;
        if edge.from != mint_source {
            apply_delta(
                nodes.get_mut(&edge.from).expect("node exists"),
                edge.asset,
                signed
                    .checked_neg()
                    .ok_or(LedgerBuildError::DeltaOverflow(edge.provenance.movement_id))?,
                edge.provenance.movement_id,
            )?;
        }
        if edge.to != burn_sink {
            apply_delta(
                nodes.get_mut(&edge.to).expect("node exists"),
                edge.asset,
                signed,
                edge.provenance.movement_id,
            )?;
        }

        {
            let sender = nodes.get_mut(&edge.from).expect("node exists");
            let stats = sender
                .flow_stats
                .entry(edge.asset)
                .or_insert_with(FlowStats::default);
            stats.outflow = stats
                .outflow
                .checked_add(edge.amount)
                .ok_or(LedgerBuildError::DeltaOverflow(edge.provenance.movement_id))?;
            stats.counterparties.insert(edge.to);
        }
        {
            let receiver = nodes.get_mut(&edge.to).expect("node exists");
            let stats = receiver
                .flow_stats
                .entry(edge.asset)
                .or_insert_with(FlowStats::default);
            stats.inflow = stats
                .inflow
                .checked_add(edge.amount)
                .ok_or(LedgerBuildError::DeltaOverflow(edge.provenance.movement_id))?;
            stats.counterparties.insert(edge.from);
        }
    }

    for node in nodes.values_mut() {
        node.delta.retain(|_, value| !value.is_zero());
    }

    Ok(TVFG {
        nodes,
        edges,
        by_address,
        by_movement,
        mint_source,
        burn_sink,
        total_minted,
        total_burned,
        builder_version: TVFG_BUILDER_VERSION,
    })
}

fn edge_from_movement(
    movement: &Movement,
    by_address: &BTreeMap<Address, NodeId>,
    chain_id: u64,
    mint_source: NodeId,
    burn_sink: NodeId,
) -> Edge {
    let mint = movement.from == Address::ZERO;
    let burn = movement.to == Address::ZERO;
    let from_address = if mint {
        MINT_SOURCE_ADDRESS
    } else {
        movement.from
    };
    let to_address = if burn { BURN_SINK_ADDRESS } else { movement.to };
    let from = if mint {
        mint_source
    } else {
        by_address[&from_address]
    };
    let to = if burn {
        burn_sink
    } else {
        by_address[&to_address]
    };
    Edge {
        id: 0,
        from,
        to,
        asset: asset_lane_id(chain_id, &movement.asset),
        asset_kind: asset_kind(&movement.asset),
        amount: movement.amount,
        mint,
        burn,
        provenance: EdgeProvenance {
            movement_id: movement.movement_id,
            source: movement.movement_source,
            frame_index: movement.frame_index,
            log_index: movement.log_index,
            trace_address: movement.origin_trace.clone(),
            execution_index: movement.execution_index,
            call_depth: movement.call_depth,
            origin_uncertain: movement.origin_uncertain,
            emitter: Some(movement.execution_caller),
            storage_host: None,
            call_sighash: None,
            trace_raw_index: movement.trace_raw_index,
            host_trace_depth: movement.host_trace_depth,
            execution_caller: movement.execution_caller,
        },
    }
}

fn canonical_sort_key(
    edge: &Edge,
    nodes: &BTreeMap<NodeId, Node>,
) -> (
    u32,
    usize,
    u32,
    u32,
    Address,
    Address,
    alloy_primitives::B256,
    U256,
    u64,
) {
    (
        edge.provenance.execution_index,
        edge.provenance.frame_index.unwrap_or(usize::MAX),
        edge.provenance.log_index.unwrap_or(u32::MAX),
        edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
        nodes[&edge.from].address,
        nodes[&edge.to].address,
        edge.asset,
        edge.amount,
        edge.provenance.movement_id,
    )
}

#[must_use]
pub fn asset_lane_id(chain_id: u64, asset: &AssetId) -> alloy_primitives::B256 {
    let mut payload = Vec::with_capacity(8 + 64);
    payload.extend_from_slice(&chain_id.to_be_bytes());
    match asset {
        AssetId::NativeEth => payload.extend_from_slice(&[0u8; 32]),
        AssetId::Erc20(address) => {
            payload.extend_from_slice(&[1u8]);
            payload.extend_from_slice(address.as_slice());
        }
        AssetId::Nft(address, token_id) => {
            payload.extend_from_slice(&[2u8]);
            payload.extend_from_slice(address.as_slice());
            payload.extend_from_slice(&token_id.to_be_bytes::<32>());
        }
        AssetId::Erc1155(address, token_id) => {
            payload.extend_from_slice(&[3u8]);
            payload.extend_from_slice(address.as_slice());
            payload.extend_from_slice(&token_id.to_be_bytes::<32>());
        }
    }
    let mut hasher = Keccak::v256();
    let mut out = [0u8; 32];
    hasher.update(&payload);
    hasher.finalize(&mut out);
    alloy_primitives::B256::from(out)
}

fn asset_kind(asset: &AssetId) -> AssetKind {
    match asset {
        AssetId::NativeEth => AssetKind::Native,
        AssetId::Erc20(_) => AssetKind::Erc20,
        AssetId::Nft(_, _) => AssetKind::Erc721,
        AssetId::Erc1155(_, _) => AssetKind::Erc1155,
    }
}

fn apply_delta(
    node: &mut Node,
    lane: alloy_primitives::B256,
    delta: I256,
    movement_id: u64,
) -> Result<(), LedgerBuildError> {
    let current = node.delta.get(&lane).copied().unwrap_or(I256::ZERO);
    node.delta.insert(
        lane,
        current
            .checked_add(delta)
            .ok_or(LedgerBuildError::DeltaOverflow(movement_id))?,
    );
    Ok(())
}

/// Collapse transparent relay nodes from the TVFG.
///
/// A relay node is a pure pass-through address (e.g. a V4 hook callback,
/// router intermediary) that:
/// - Has zero net delta across ALL lanes (after the builder's zero-prune)
/// - Is not the mint source, burn sink, tx signer, or tx recipient
/// - Has low counterparty diversity (≤3 unique sources AND ≤3 unique targets)
///
/// The counterparty diversity check distinguishes relays from DEX pools:
/// a relay routes for 1-2 counterparties, while a DEX pool aggregates from
/// many distinct addresses. DEX pools also have non-zero per-lane deltas
/// (receive token A, send token B) so they fail the zero-delta check anyway.
///
/// Collapsing rewires edges to bypass the intermediate node. For fan-out
/// (1 in, N out), all outbound edges point back to the single inbound source.
/// For fan-in (N in, 1 out), the outbound edge uses the nearest inbound source.
/// For balanced (N:N), edges are paired by execution order.
/// Collapse transparent relay nodes. `protect_tx_to` should be `false` when
/// `tx.to` is infrastructure (a public router/aggregator), so that such a
/// pass-through `tx.to` (e.g. the Uniswap V2 router in a `swapExactTokensForETH`
/// sell) can be collapsed and the underlying pool exchange leg can close.
pub fn collapse_relay_nodes(
    tvfg: &mut TVFG,
    tx_signer: Address,
    tx_to: Option<Address>,
    protect_tx_to: bool,
) {
    let protected: BTreeSet<NodeId> = {
        let mut set = BTreeSet::new();
        set.insert(tvfg.mint_source);
        set.insert(tvfg.burn_sink);
        if let Some(id) = tvfg.by_address.get(&tx_signer) {
            set.insert(*id);
        }
        if protect_tx_to {
            if let Some(to) = tx_to {
                if let Some(id) = tvfg.by_address.get(&to) {
                    set.insert(*id);
                }
            }
        }
        set
    };

    // Identify relay candidates using counterparty diversity threshold.
    let relay_node_ids: Vec<NodeId> = tvfg
        .nodes
        .values()
        .filter(|node| {
            // Zero net delta (delta map is empty after builder's zero-prune)
            if !node.delta.is_empty() {
                return false;
            }
            if protected.contains(&node.id) {
                return false;
            }
            // Must have edges in both directions
            if node.inbound.is_empty() || node.outbound.is_empty() {
                return false;
            }
            // Counterparty diversity: count unique source/target addresses.
            // A relay routes for 1-3 counterparties; a DEX has many.
            let unique_sources: BTreeSet<NodeId> = node
                .inbound
                .iter()
                .map(|eid| tvfg.edges[*eid as usize].from)
                .collect();
            let unique_targets: BTreeSet<NodeId> = node
                .outbound
                .iter()
                .map(|eid| tvfg.edges[*eid as usize].to)
                .collect();
            unique_sources.len() <= 3 && unique_targets.len() <= 3
        })
        .map(|node| node.id)
        .collect();

    if relay_node_ids.is_empty() {
        return;
    }

    for relay_id in &relay_node_ids {
        let relay_node = match tvfg.nodes.get(relay_id) {
            Some(n) => n.clone(),
            None => continue,
        };

        let mut inbound_ids: Vec<EdgeId> = relay_node.inbound.iter().copied().collect();
        let mut outbound_ids: Vec<EdgeId> = relay_node.outbound.iter().copied().collect();
        inbound_ids.sort_by_key(|eid| tvfg.edges[*eid as usize].provenance.execution_index);
        outbound_ids.sort_by_key(|eid| tvfg.edges[*eid as usize].provenance.execution_index);

        // Rewire outbound edges to bypass this relay node.
        // Strategy depends on in/out ratio:
        let mut inbound_to_remove = Vec::new();

        if inbound_ids.len() == outbound_ids.len() {
            // Balanced: pair by execution order (original behavior)
            for (in_id, out_id) in inbound_ids.iter().zip(outbound_ids.iter()) {
                let source_node_id = tvfg.edges[*in_id as usize].from;
                tvfg.edges[*out_id as usize].from = source_node_id;
                if let Some(source_node) = tvfg.nodes.get_mut(&source_node_id) {
                    source_node.outbound.insert(*out_id);
                }
                inbound_to_remove.push(*in_id);
            }
        } else if inbound_ids.len() == 1 {
            // Fan-out: single source feeds all outbound edges
            let source_node_id = tvfg.edges[inbound_ids[0] as usize].from;
            for out_id in &outbound_ids {
                tvfg.edges[*out_id as usize].from = source_node_id;
                if let Some(source_node) = tvfg.nodes.get_mut(&source_node_id) {
                    source_node.outbound.insert(*out_id);
                }
            }
            inbound_to_remove.push(inbound_ids[0]);
        } else if outbound_ids.len() == 1 {
            // Fan-in: use the nearest inbound source (first by execution order)
            let source_node_id = tvfg.edges[inbound_ids[0] as usize].from;
            tvfg.edges[outbound_ids[0] as usize].from = source_node_id;
            if let Some(source_node) = tvfg.nodes.get_mut(&source_node_id) {
                source_node.outbound.insert(outbound_ids[0]);
            }
            inbound_to_remove.extend_from_slice(&inbound_ids);
        } else {
            // General unequal case: pair greedily by execution proximity,
            // rewire matched pairs, drop unmatched inbound edges.
            let pairs = inbound_ids.len().min(outbound_ids.len());
            for i in 0..pairs {
                let source_node_id = tvfg.edges[inbound_ids[i] as usize].from;
                tvfg.edges[outbound_ids[i] as usize].from = source_node_id;
                if let Some(source_node) = tvfg.nodes.get_mut(&source_node_id) {
                    source_node.outbound.insert(outbound_ids[i]);
                }
            }
            // Remaining outbound edges (if out > in): use last inbound source
            if outbound_ids.len() > inbound_ids.len() {
                let last_source = tvfg.edges[inbound_ids[pairs - 1] as usize].from;
                for out_id in &outbound_ids[pairs..] {
                    tvfg.edges[*out_id as usize].from = last_source;
                    if let Some(source_node) = tvfg.nodes.get_mut(&last_source) {
                        source_node.outbound.insert(*out_id);
                    }
                }
            }
            inbound_to_remove.extend_from_slice(&inbound_ids);
        }

        // Remove inbound edge refs from source nodes
        for in_id in &inbound_to_remove {
            let source_node_id = tvfg.edges[*in_id as usize].from;
            if let Some(source_node) = tvfg.nodes.get_mut(&source_node_id) {
                source_node.outbound.remove(in_id);
            }
        }

        // Remove the relay node from the graph
        tvfg.nodes.remove(relay_id);
        tvfg.by_address.retain(|_, nid| *nid != *relay_id);
    }

    // Rebuild edges vec: remove edges whose from/to is a removed relay node.
    let removed_set: BTreeSet<NodeId> = relay_node_ids.iter().copied().collect();
    let kept_edges: Vec<Edge> = tvfg
        .edges
        .iter()
        .filter(|edge| !removed_set.contains(&edge.from) && !removed_set.contains(&edge.to))
        .cloned()
        .collect();

    // Reassign edge IDs sequentially
    let mut new_edges = Vec::with_capacity(kept_edges.len());
    let mut new_by_movement = BTreeMap::new();
    for node in tvfg.nodes.values_mut() {
        node.inbound.clear();
        node.outbound.clear();
    }
    for (new_id, mut edge) in kept_edges.into_iter().enumerate() {
        let old_movement_id = edge.provenance.movement_id;
        edge.id = new_id as u32;
        new_by_movement.insert(old_movement_id, edge.id);
        if let Some(node) = tvfg.nodes.get_mut(&edge.from) {
            node.outbound.insert(edge.id);
        }
        if let Some(node) = tvfg.nodes.get_mut(&edge.to) {
            node.inbound.insert(edge.id);
        }
        new_edges.push(edge);
    }
    tvfg.edges = new_edges;
    tvfg.by_movement = new_by_movement;
}
