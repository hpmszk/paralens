//! TVFG builder: **raw transfer spine** (I1) uses sealed L1 ledger parties; **flow_stats** + **multi-role**
//! labels implement gross-flow counterparty visibility without dropping edges.
//!
//! **Delegatecall / proxy erratum (I2):** §6.1-style `storage_owner` substitution must **not** replace
//! ERC-20 / ERC-1155 / NFT `Transfer` bearer addresses — that collapses distinct economic seats onto
//! the token host and creates false self-loops. `storage_owner` is retained on each edge as
//! [`Edge::evm_storage_host`] for audit only.
#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256, U256};

use crate::enrichment::{ChainSpecTag, EnrichedTransfer, TransferRef};
use crate::reconstruction::AssetId;

use crate::value_flow::chain_spec::ChainSpec;
use crate::value_flow::constants::{LOGICAL_BURN_SINK, LOGICAL_MINT_SOURCE, TVFG_BUILDER_VERSION};
use crate::value_flow::errors::TvfgBuildError;
use crate::value_flow::projections::tvfg_asset_id;
use crate::value_flow::tvfg::{
    AssetKind, Edge, EdgeKind, IdentityAnnotation, IdentityKind, Node, Role,
    TransactionValueFlow, TxContext,
};

#[must_use = "route TVFG artefacts to motif detectors / archival sinks"]
pub fn build_tvfg(
    transfers: &[EnrichedTransfer],
    ctx: &TxContext,
    chain_spec: &ChainSpec,
) -> Result<TransactionValueFlow, TvfgBuildError> {
    duplicate_guard(transfers)?;

    let mut graph = TransactionValueFlow {
        nodes: BTreeMap::new(),
        edges: Vec::with_capacity(transfers.len()),
        by_address: BTreeMap::new(),
        by_transfer_ref: BTreeMap::new(),
        roles: BTreeMap::new(),
        identities: BTreeMap::new(),
        mint_source_node_id: 0,
        burn_sink_node_id: 0,
        actor: 0,
        operator: None,
        gas_payer: 0,
        total_minted: BTreeMap::new(),
        total_burned: BTreeMap::new(),
        identity_annotations: Vec::new(),
        builder_version: TVFG_BUILDER_VERSION,
    };

    phase1_populate(transfers, ctx, chain_spec, &mut graph)?;
    phase2_deltas_and_flow_stats(&mut graph)?;
    phase3_multi_roles(&mut graph)?;

    phase4_identity(transfers, ctx, chain_spec, &mut graph)?;
    phase5_actor_resolution(&mut graph, ctx)?;
    phase_post_actor_pinning(&mut graph);
    mirror_role_sets(&mut graph);
    phase6_validate(transfers, &graph)?;
    // dbg!(&graph);
    Ok(graph)
}

fn duplicate_guard(slice: &[EnrichedTransfer]) -> Result<(), TvfgBuildError> {
    let mut seen = BTreeSet::new();
    for transfer in slice {
        if !seen.insert(transfer.transfer_ref) {
            return Err(TvfgBuildError::DuplicateTransferRef(transfer.transfer_ref));
        }
    }
    Ok(())
}

/// Sealed L1 movement parties — **never** collapse both ends to `storage_owner` for token legs.
fn ledger_endpoints(t: &EnrichedTransfer) -> (Address, Address) {
    let from = if t.raw_from == Address::ZERO {
        LOGICAL_MINT_SOURCE
    } else {
        t.from
    };
    let to = if t.raw_to == Address::ZERO {
        LOGICAL_BURN_SINK
    } else {
        t.to
    };
    (from, to)
}

fn classify_asset_kind(asset: &AssetId, chain_spec: &ChainSpec) -> AssetKind {
    match asset {
        AssetId::NativeEth => AssetKind::Native,
        AssetId::Erc20(contract) => {
            if chain_spec.is_wrapped_native_bytecode(*contract) {
                AssetKind::WrappedNative
            } else {
                AssetKind::Erc20
            }
        }
        AssetId::Nft(_, _) | AssetId::Erc1155(_, _) => AssetKind::Synthetic,
    }
}

fn classify_edge_kind(tags: &[ChainSpecTag], asset_kind: AssetKind, mint: bool) -> EdgeKind {
    use ChainSpecTag::*;
    let deposit = tags.iter().any(|t| matches!(t, WrappedNativeDeposit));
    let withdraw = tags.iter().any(|t| matches!(t, WrappedNativeWithdraw));
    if withdraw {
        return EdgeKind::Unwrap;
    }
    if deposit && (asset_kind == AssetKind::Native || mint) {
        return EdgeKind::Wrap;
    }
    EdgeKind::Transfer
}

fn phase1_populate(
    enriched: &[EnrichedTransfer],
    ctx: &TxContext,
    chain_spec: &ChainSpec,
    graph: &mut TransactionValueFlow,
) -> Result<(), TvfgBuildError> {
    let mut ordering: Vec<usize> = (0..enriched.len()).collect();
    ordering.sort_by(|&lhs_idx, &rhs_idx| {
        let lhs = &enriched[lhs_idx];
        let rhs = &enriched[rhs_idx];
        lhs.frame_index
            .cmp(&rhs.frame_index)
            .then_with(|| lhs.transfer_ref.cmp(&rhs.transfer_ref))
    });
    let mut universe = BTreeSet::new();
    universe.insert(LOGICAL_MINT_SOURCE);
    universe.insert(LOGICAL_BURN_SINK);
    hydrate_context_accounts(ctx, &mut universe)?;
    for &idx in &ordering {
        let row = &enriched[idx];
        let (lf, lt) = ledger_endpoints(row);
        if lf != LOGICAL_MINT_SOURCE {
            universe.insert(lf);
        }
        if lt != LOGICAL_BURN_SINK {
            universe.insert(lt);
        }
    }
    for (ordinal, address) in universe.into_iter().enumerate() {
        let node_id = ordinal as u32;
        graph.nodes.insert(
            node_id,
            Node {
                id: node_id,
                canonical_address: address,
                roles: BTreeSet::new(),
                delta: BTreeMap::new(),
                flow_stats: BTreeMap::new(),
                outbound_edges: BTreeSet::new(),
                inbound_edges: BTreeSet::new(),
            },
        );
        graph.by_address.insert(address, node_id);
    }

    graph.mint_source_node_id = lookup_node(graph, LOGICAL_MINT_SOURCE)?;
    graph.burn_sink_node_id = lookup_node(graph, LOGICAL_BURN_SINK)?;
    let mut stitched_edges = Vec::<Edge>::with_capacity(enriched.len());
    let mut edge_counter: u32 = 0;

    for &ordinal in &ordering {
        let row = &enriched[ordinal];
        let (from_addr, to_addr) = ledger_endpoints(row);
        let from_id = lookup_node(graph, from_addr)?;
        let to_id = lookup_node(graph, to_addr)?;
        let asset_kind = classify_asset_kind(&row.movement_asset, chain_spec);
        let mint_flag = row.raw_from == Address::ZERO;
        let edge_kind = classify_edge_kind(&row.chain_spec_tags, asset_kind, mint_flag);

        let edge_id = edge_counter;
        edge_counter += 1;
        let lane = tvfg_asset_id(&row.movement_asset, ctx.chain_id);

        let edge = Edge {
            id: edge_id,
            from: from_id,
            to: to_id,
            asset: lane,
            asset_kind,
            edge_kind,
            amount: row.amount,
            frame_index: row.frame_index,
            mint: mint_flag,
            burn: row.raw_to == Address::ZERO,
            transfer_ref: row.transfer_ref,
            chain_spec_tags: row.chain_spec_tags.clone(),
            evm_storage_host: row.storage_owner,
        };

        graph
            .nodes
            .get_mut(&from_id)
            .unwrap()
            .outbound_edges
            .insert(edge_id);

        graph
            .nodes
            .get_mut(&to_id)
            .unwrap()
            .inbound_edges
            .insert(edge_id);
        
        graph.by_transfer_ref.insert(edge.transfer_ref, edge_id);
        stitched_edges.push(edge);
    }

    stitched_edges.sort_by(|a, b| {
        a.frame_index
            .cmp(&b.frame_index)
            .then_with(|| a.transfer_ref.cmp(&b.transfer_ref))
    });

    graph.edges = stitched_edges;
    tracing::debug!(
        target = "TVFG",
        phase = 1u8,
        nodes = graph.nodes.len(),
        edges = graph.edges.len()
    );
    Ok(())
}

fn hydrate_context_accounts(context: &TxContext, ledger: &mut BTreeSet<Address>) -> Result<(), TvfgBuildError> {
    ledger.insert(context.tx_from);
    if let Some(dest) = context.tx_to.filter(|a| *a != Address::ZERO) {
        ledger.insert(dest);
    }
    if context.is_eip4337 {
        if let Some(s) = context.aa_sender.filter(|a| *a != Address::ZERO) {
            ledger.insert(s);
        }
        if let Some(pm) = context.aa_paymaster.filter(|a| *a != Address::ZERO) {
            ledger.insert(pm);
        }
    }
    Ok(())
}

fn lookup_node(graph: &TransactionValueFlow, address: Address) -> Result<u32, TvfgBuildError> {
    graph
        .by_address
        .get(&address)
        .copied()
        .ok_or(TvfgBuildError::AddressNotInGraph(address))
}

fn phase2_deltas_and_flow_stats(graph: &mut TransactionValueFlow) -> Result<(), TvfgBuildError> {
    let mint_id = graph.mint_source_node_id;
    let burn_id = graph.burn_sink_node_id;

    for edge in &graph.edges {
        let signed = signed_amount_positive(edge.transfer_ref, edge.amount)?;

        if edge.from != mint_id {
            apply_signed_delta(
                &mut graph.nodes.get_mut(&edge.from).unwrap().delta,
                edge.asset,
                signed
                    .checked_neg()
                    .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?,
                edge.transfer_ref,
            )?;
        }
        if edge.to != burn_id {
            apply_signed_delta(
                &mut graph.nodes.get_mut(&edge.to).unwrap().delta,
                edge.asset,
                signed,
                edge.transfer_ref,
            )?;
        }

        if edge.mint {
            let slot = graph.total_minted.entry(edge.asset).or_insert(U256::ZERO);
            *slot = slot
                .checked_add(edge.amount)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;
        }
        if edge.burn {
            let slot = graph.total_burned.entry(edge.asset).or_insert(U256::ZERO);
            *slot = slot
                .checked_add(edge.amount)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;
        }
    }

    for host in graph.nodes.values_mut() {
        host.delta.retain(|_, d| !d.is_zero());
    }

    for edge in &graph.edges {
        let amt = edge.amount;
        let lane = edge.asset;
        let from_n = edge.from;
        let to_n = edge.to;

        {
            let sender = graph.nodes.get_mut(&from_n).unwrap();
            let stats = sender.flow_stats.entry(lane).or_default();
            stats.outflow = stats
                .outflow
                .checked_add(amt)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;
            stats.counterparties.insert(to_n);
        }
        {
            let recv = graph.nodes.get_mut(&to_n).unwrap();
            let stats = recv.flow_stats.entry(lane).or_default();
            stats.inflow = stats
                .inflow
                .checked_add(amt)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;
            stats.counterparties.insert(from_n);
        }
    }

    tracing::debug!(target = "TVFG", phase = 2u8, "deltas + flow_stats");
    Ok(())
}

fn signed_amount_positive(label: TransferRef, amount: U256) -> Result<I256, TvfgBuildError> {
    amount
        .try_into()
        .map_err(|_| TvfgBuildError::AmountNotRepresentableAsI256(label))
}

fn apply_signed_delta(
    account: &mut BTreeMap<alloy_primitives::B256, I256>,
    lane: alloy_primitives::B256,
    delta: I256,
    rf: TransferRef,
) -> Result<(), TvfgBuildError> {
    let prior = account.get(&lane).copied().unwrap_or(I256::ZERO);
    account.insert(
        lane,
        prior
            .checked_add(delta)
            .ok_or(TvfgBuildError::DeltaOverflow(rf))?,
    );
    Ok(())
}

fn phase3_multi_roles(graph: &mut TransactionValueFlow) -> Result<(), TvfgBuildError> {
    let mint = graph.mint_source_node_id;
    let burn = graph.burn_sink_node_id;
    let staging: Vec<u32> = graph.nodes.keys().copied().collect();

    for nid in staging {
        if nid == mint {
            graph.nodes.get_mut(&nid).unwrap().roles = BTreeSet::from([Role::Source]);
            continue;
        }
        if nid == burn {
            graph.nodes.get_mut(&nid).unwrap().roles = BTreeSet::from([Role::Sink]);
            continue;
        }

        let node = graph.nodes.get(&nid).unwrap();
        let mut rb = BTreeSet::new();

        let mut lane_cross = false;
        for st in node.flow_stats.values() {
            if st.inflow > U256::ZERO && st.outflow > U256::ZERO {
                lane_cross = true;
                break;
            }
        }

        let mut gross_in = U256::ZERO;
        let mut gross_out = U256::ZERO;
        let mut peer_union = BTreeSet::new();
        for st in node.flow_stats.values() {
            gross_in = gross_in
                .checked_add(st.inflow)
                .ok_or(TvfgBuildError::GrossFlowAggregateOverflow(nid))?;
            gross_out = gross_out
                .checked_add(st.outflow)
                .ok_or(TvfgBuildError::GrossFlowAggregateOverflow(nid))?;
            peer_union.extend(st.counterparties.iter().copied());
        }
        let multi_peer_router =
            gross_in > U256::ZERO && gross_out > U256::ZERO && peer_union.len() >= 2;

        if lane_cross || multi_peer_router {
            rb.insert(Role::Counterparty);
        }

        let nonzero: Vec<_> = node.delta.iter().filter(|(_, v)| !v.is_zero()).collect();
        if nonzero.is_empty() {
            rb.insert(Role::Conduit);
        } else {
            let all_pos = nonzero.iter().all(|(_, v)| v.is_positive());
            let all_neg = nonzero.iter().all(|(_, v)| v.is_negative());
            if all_pos {
                rb.insert(Role::Source);
            } else if all_neg {
                rb.insert(Role::Sink);
            } else {
                rb.insert(Role::Counterparty);
            }
        }

        graph.nodes.get_mut(&nid).unwrap().roles = rb;
    }

    tracing::debug!(target = "TVFG", phase = 3u8, "multi-role pass");
    Ok(())
}

fn phase4_identity(
    enriched: &[EnrichedTransfer],
    ctx: &TxContext,
    specification: &ChainSpec,
    graph: &mut TransactionValueFlow,
) -> Result<(), TvfgBuildError> {
    let by_ref: BTreeMap<TransferRef, usize> = enriched
        .iter()
        .enumerate()
        .map(|(i, r)| (r.transfer_ref, i))
        .collect();

    let mut overlays = BTreeSet::new();
    let staging: Vec<u32> = graph.nodes.keys().copied().collect();

    for candidate in staging {
        if candidate == graph.mint_source_node_id || candidate == graph.burn_sink_node_id {
            continue;
        }

        let addr = graph.nodes[&candidate].canonical_address;
        if !specification.is_wrapped_native_bytecode(addr) {
            continue;
        }

        let mut tag_bucket = BTreeSet::new();
        for e in graph
            .edges
            .iter()
            .filter(|e| e.from == candidate || e.to == candidate)
        {
            tag_bucket.extend(e.chain_spec_tags.iter().copied());
            tag_bucket.extend(enriched[by_ref[&e.transfer_ref]].chain_spec_tags.iter().copied());
        }

        let has_dep = tag_bucket.iter().any(|t| matches!(t, ChainSpecTag::WrappedNativeDeposit));
        let has_wd = tag_bucket.iter().any(|t| matches!(t, ChainSpecTag::WrappedNativeWithdraw));
        let touches_wrap = graph.edges.iter().any(|e| {
            e.edge_kind == EdgeKind::Wrap && (e.from == candidate || e.to == candidate)
        });

        if !((has_dep && has_wd) || (has_dep && touches_wrap)) {
            continue;
        }

        overlays.insert(candidate);
        append_identity_annotation(candidate, graph, enriched, &by_ref, ctx)?;
        graph
            .identities
            .entry(candidate)
            .or_insert(IdentityKind::WrappedNative);
    }

    for id in &overlays {
        let pivot = graph.nodes.get_mut(id).unwrap();
        if pivot.roles.contains(&Role::Actor) {
            continue;
        }
        pivot.roles.insert(Role::Identity);
    }

    tracing::debug!(target = "TVFG", phase = 4u8, overlays = overlays.len());
    Ok(())
}

fn append_identity_annotation(
    identity: u32,
    graph: &mut TransactionValueFlow,
    enriched: &[EnrichedTransfer],
    by_ref: &BTreeMap<TransferRef, usize>,
    ctx: &TxContext,
) -> Result<(), TvfgBuildError> {
    let native_lane = tvfg_asset_id(&AssetId::NativeEth, ctx.chain_id);
    let mut gross = U256::ZERO;
    let mut wrapped_lane = None::<alloy_primitives::B256>;
    let mint_logical = graph.mint_source_node_id;

    for edge in graph.edges.iter().filter(|e| {
        e.from == mint_logical || e.from == identity || e.to == identity
    }) {
        if edge.asset == native_lane {
            continue;
        }
        let touches = edge.to == identity || edge.from == identity;
        let mint_leg = edge.mint || edge.from == mint_logical;
        if mint_leg && touches {
            gross = gross
                .checked_add(edge.amount)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;
            wrapped_lane = Some(edge.asset);
            let _ = enriched
                .get(by_ref[&edge.transfer_ref])
                .expect("edge lines up with enrichment");
        }
    }

    if let Some(w) = wrapped_lane {
        graph.identity_annotations.push(IdentityAnnotation {
            wrapper_node: identity,
            kind: IdentityKind::WrappedNative,
            native_lane,
            wrapped_lane: w,
            gross_amount: gross,
        });
    }

    Ok(())
}

fn phase5_actor_resolution(graph: &mut TransactionValueFlow, context: &TxContext) -> Result<(), TvfgBuildError> {
    if context.is_eip4337 {
        let beneficiary = context
            .aa_sender
            .filter(|a| *a != Address::ZERO)
            .ok_or(TvfgBuildError::AaMissingSender)?;
        graph.actor = lookup_node(graph, beneficiary)?;
        graph.operator = Some(lookup_node(graph, context.tx_from)?);
        graph.gas_payer = match context
            .aa_paymaster
            .filter(|a| *a != Address::ZERO)
            .map(|pm| lookup_node(graph, pm))
        {
            Some(Ok(pm_id)) => pm_id,
            _ => graph.actor,
        };
        if let Some(op) = graph.operator {
            let n = graph.nodes.get_mut(&op).unwrap();
            if !n.roles.contains(&Role::Identity) {
                n.roles.insert(Role::Conduit);
            }
        }
    } else {
        graph.actor = lookup_node(graph, context.tx_from)?;
        graph.operator = None;
        graph.gas_payer = graph.actor;
    }

    graph.nodes.get_mut(&graph.actor).unwrap().roles = BTreeSet::from([Role::Actor]);

    tracing::debug!(target = "TVFG", phase = 5u8, actor = graph.actor);
    Ok(())
}

fn phase_post_actor_pinning(graph: &mut TransactionValueFlow) {
    let actor = graph.actor;
    let mint = graph.mint_source_node_id;
    let burn = graph.burn_sink_node_id;

    for (&nid, node) in graph.nodes.iter_mut() {
        if nid == actor {
            node.roles = BTreeSet::from([Role::Actor]);
            continue;
        }
        if nid == mint {
            node.roles = BTreeSet::from([Role::Source]);
            continue;
        }
        if nid == burn {
            node.roles = BTreeSet::from([Role::Sink]);
            continue;
        }
    }

    let staging: Vec<u32> = graph
        .nodes
        .keys()
        .copied()
        .filter(|id| *id != actor && *id != mint && *id != burn)
        .collect();
    let overlay_clone = graph.identities.clone();
    for nid in staging {
        if overlay_clone.contains_key(&nid)
            && !graph.nodes[&nid].roles.contains(&Role::Actor)
        {
            graph.nodes.get_mut(&nid).unwrap().roles.insert(Role::Identity);
        }
    }
}

fn mirror_role_sets(graph: &mut TransactionValueFlow) {
    graph.roles.clear();
    for (&id, node) in &graph.nodes {
        graph.roles.insert(id, node.roles.clone());
    }
}

fn phase6_validate(enriched: &[EnrichedTransfer], graph: &TransactionValueFlow) -> Result<(), TvfgBuildError> {
    fail(validate_delta_conservation(graph))?;
    fail(validate_edge_bijection(enriched, graph))?;
    fail(validate_role_mirror(graph))?;
    fail(validate_role_semantics(graph))?;
    fail(validate_actor_singleton(graph))?;
    fail(validate_identity_semantics(graph))?;
    Ok(())
}

fn fail(r: Result<(), String>) -> Result<(), TvfgBuildError> {
    r.map_err(|message| TvfgBuildError::InvariantViolation { phase: 6, message })
}

fn validate_delta_conservation(graph: &TransactionValueFlow) -> Result<(), String> {
    let mut lanes = BTreeSet::new();
    lanes.extend(graph.total_minted.keys().copied());
    lanes.extend(graph.total_burned.keys().copied());
    for n in graph.nodes.values() {
        lanes.extend(n.delta.keys().copied());
    }

    let mint_idx = graph.mint_source_node_id;
    let burn_idx = graph.burn_sink_node_id;

    for lane in lanes {
        let minted = graph.total_minted.get(&lane).copied().unwrap_or(U256::ZERO);
        let burned = graph.total_burned.get(&lane).copied().unwrap_or(U256::ZERO);
        let net_supply = subtract_u256_signed(minted, burned)?;

        let ledger_sum = graph
            .nodes
            .values()
            .filter(|n| n.id != mint_idx && n.id != burn_idx)
            .try_fold(I256::ZERO, |acc, node| {
                acc.checked_add(node.delta.get(&lane).copied().unwrap_or(I256::ZERO))
                    .ok_or_else(|| format!("Δ sum overflow {:?}", lane))
            })?;

        if ledger_sum != net_supply {
            return Err(format!(
                "I4 Δ breach lane {:?}: Σ {:?}", lane, ledger_sum
            ));
        }
    }
    Ok(())
}

fn subtract_u256_signed(minted: U256, burned: U256) -> Result<I256, String> {
    match minted.cmp(&burned) {
        Ordering::Equal => Ok(I256::ZERO),
        Ordering::Greater => {
            let d = minted
                .checked_sub(burned)
                .ok_or_else(|| "minted-burn".to_string())?;
            I256::try_from(d).map_err(|_| "I256 lane mass".into())
        }
        Ordering::Less => {
            let d = burned
                .checked_sub(minted)
                .ok_or_else(|| "burn-mint".to_string())?;
            let m = I256::try_from(d).map_err(|_| "I256 drain".to_string())?;
            m.checked_neg()
                .ok_or_else(|| "neg overflow".to_string())
        }
    }
}

fn validate_edge_bijection(enriched: &[EnrichedTransfer], graph: &TransactionValueFlow) -> Result<(), String> {
    if enriched.len() != graph.edges.len() {
        return Err(format!(
            "I1 cardinality {} vs {}",
            enriched.len(),
            graph.edges.len()
        ));
    }
    for row in enriched {
        verify_nonzero_diagonal_claim(row)?;
        let eid = graph
            .by_transfer_ref
            .get(&row.transfer_ref)
            .ok_or_else(|| format!("missing edge {:?}", row.transfer_ref))?;
        let edge = graph
            .edges
            .get(*eid as usize)
            .ok_or_else(|| format!("stale id {}", eid))?;
        if edge.amount != row.amount || edge.frame_index != row.frame_index {
            return Err(format!("payload drift {:?}", row.transfer_ref));
        }
    }
    Ok(())
}

fn verify_nonzero_diagonal_claim(row: &EnrichedTransfer) -> Result<(), String> {
    if row.raw_from == Address::ZERO && row.raw_to == Address::ZERO {
        return Err(format!("0→0 {:?}", row.transfer_ref));
    }
    Ok(())
}

fn validate_role_mirror(graph: &TransactionValueFlow) -> Result<(), String> {
    for node in graph.nodes.values() {
        if graph.roles.get(&node.id) != Some(&node.roles) {
            return Err(format!("role mirror drift nid {}", node.id));
        }
    }
    Ok(())
}

fn validate_role_semantics(graph: &TransactionValueFlow) -> Result<(), String> {
    let mint = graph.mint_source_node_id;
    let burn = graph.burn_sink_node_id;

    for node in graph.nodes.values() {
        if node.roles.contains(&Role::Conduit) && !node.delta.is_empty() {
            return Err(format!(
                "Conduit with nonzero Δ {:?} roles {:?}",
                node.canonical_address, node.roles
            ));
        }
        if node.roles.contains(&Role::Identity) && !node.delta.is_empty() {
            return Err(format!(
                "Identity with nonzero Δ {:?}",
                node.canonical_address
            ));
        }
        if node.id != mint
            && node.id != burn
            && !node.roles.contains(&Role::Actor)
            && node.roles.iter().any(|r| matches!(r, Role::Source | Role::Sink))
            && node.delta.is_empty()
        {
            return Err(format!(
                "Source/Sink without Δ {:?} {:?}",
                node.canonical_address, node.roles
            ));
        }
    }
    Ok(())
}

fn validate_actor_singleton(graph: &TransactionValueFlow) -> Result<(), String> {
    let mut count = 0usize;
    for node in graph.nodes.values() {
        if node.roles.contains(&Role::Actor) {
            count += 1;
            if node.roles.len() != 1 {
                return Err("Actor node must carry only Role::Actor".into());
            }
        }
    }
    if count != 1 {
        return Err(format!("expected 1 Actor, got {count}"));
    }
    let an = graph.nodes.get(&graph.actor).ok_or("actor id missing")?;
    if !an.roles.contains(&Role::Actor) {
        return Err("tvfg.actor mismatch".into());
    }
    Ok(())
}

fn validate_identity_semantics(graph: &TransactionValueFlow) -> Result<(), String> {
    for node in graph.nodes.values() {
        if node.roles.contains(&Role::Identity) && graph.identities.get(&node.id).is_none() {
            return Err(format!("Identity role without classification nid {}", node.id));
        }
    }
    Ok(())
}
