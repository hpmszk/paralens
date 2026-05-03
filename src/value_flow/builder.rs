//! Deterministic construction pipeline for [`TransactionValueFlow`] (§5 L3 specification).
#![forbid(unsafe_code)]

//! **Pipeline ordering caveat (spec erratum reconciled explicitly):**
//! - §7.2’s actor polishing pass logically depends on crowned `tvfg.actor`; we therefore compute
//!   δ-based roles (`Phase 3`) → identity overlays (`Phase 4`) → actor resolution (`Phase 5`) →
//!   canonical actor promotion pass → sentinel role pinning → mirrored `roles` bookkeeping.

use std::collections::{BTreeMap, BTreeSet};
use std::cmp::Ordering;

use alloy_primitives::{Address, I256, U256};

use crate::enrichment::{ChainSpecTag, EnrichedTransfer, TransferRef};
use crate::reconstruction::AssetId;

use crate::value_flow::chain_spec::ChainSpec;
use crate::value_flow::constants::{LOGICAL_BURN_SINK, LOGICAL_MINT_SOURCE, TVFG_BUILDER_VERSION};
use crate::value_flow::errors::TvfgBuildError;
use crate::value_flow::projections::{canonical_address, tvfg_asset_id};
use crate::value_flow::tvfg::{
    Edge, IdentityAnnotation, IdentityKind, Node, Role, TransactionValueFlow, TxContext,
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

    phase1_populate(transfers, ctx, &mut graph)?;
    phase2_aggregate_deltas(&mut graph)?;
    phase3_roles_delta_pass(&mut graph);
    phase4_identity(transfers, ctx, chain_spec, &mut graph)?;
    phase5_actor_resolution(&mut graph, ctx)?;
    phase_post_actor_promotion(&mut graph);
    mirror_roles_into_map(&mut graph);
    phase6_validate(transfers, &graph)?;
    tracing::debug!(target = "TVFG", phase = 6u8, checkpoint = "final validation");
    dbg!(&graph);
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

fn phase1_populate(
    enriched: &[EnrichedTransfer],
    ctx: &TxContext,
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

    let mut address_lane = BTreeSet::new();
    address_lane.insert(LOGICAL_MINT_SOURCE);
    address_lane.insert(LOGICAL_BURN_SINK);
    hydrate_context_accounts(ctx, &mut address_lane)?;

    for &idx in &ordering {
        let transfer = &enriched[idx];
        if transfer.raw_from != Address::ZERO {
            address_lane.insert(canonical_address(transfer.from, transfer.storage_owner));
        }
        if transfer.raw_to != Address::ZERO {
            address_lane.insert(canonical_address(transfer.to, transfer.storage_owner));
        }
    }

    for (ordinal, address) in address_lane.into_iter().enumerate() {
        let node_id = ordinal as u32;
        graph.nodes.insert(
            node_id,
            Node {
                id: node_id,
                canonical_address: address,
                role: Role::Conduit,
                delta: BTreeMap::new(),
                outbound_edges: BTreeSet::new(),
                inbound_edges: BTreeSet::new(),
            },
        );
        graph.by_address.insert(address, node_id);
    }

    graph.mint_source_node_id = lookup_node(graph, LOGICAL_MINT_SOURCE)?;
    graph.burn_sink_node_id = lookup_node(graph, LOGICAL_BURN_SINK)?;

    let mut stitched_edges = Vec::<Edge>::with_capacity(enriched.len());
    let mut counter: u32 = 0;

    for &ordinal in &ordering {
        let transfer = &enriched[ordinal];

        let from_logical = if transfer.raw_from == Address::ZERO {
            LOGICAL_MINT_SOURCE
        } else {
            canonical_address(transfer.from, transfer.storage_owner)
        };

        let to_logical = if transfer.raw_to == Address::ZERO {
            LOGICAL_BURN_SINK
        } else {
            canonical_address(transfer.to, transfer.storage_owner)
        };

        let from_id = lookup_node(graph, from_logical)?;
        let to_id = lookup_node(graph, to_logical)?;
        let edge_id = counter;
        counter += 1;

        let lane = tvfg_asset_id(&transfer.movement_asset, ctx.chain_id);

        let edge = Edge {
            id: edge_id,
            from: from_id,
            to: to_id,
            asset: lane,
            amount: transfer.amount,
            frame_index: transfer.frame_index,
            mint: transfer.raw_from == Address::ZERO,
            burn: transfer.raw_to == Address::ZERO,
            transfer_ref: transfer.transfer_ref,
            chain_spec_tags: transfer.chain_spec_tags.clone(),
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

    stitched_edges.sort_by(|lhs, rhs| {
        lhs.frame_index
            .cmp(&rhs.frame_index)
            .then_with(|| lhs.transfer_ref.cmp(&rhs.transfer_ref))
    });

    graph.edges = stitched_edges;
    tracing::debug!(target = "TVFG Phase1", edges = graph.edges.len(), nodes = graph.nodes.len());
    Ok(())
}

fn hydrate_context_accounts(context: &TxContext, ledger: &mut BTreeSet<Address>) -> Result<(), TvfgBuildError> {
    ledger.insert(context.tx_from);
    if let Some(dest) = context.tx_to.filter(|addr| *addr != Address::ZERO) {
        ledger.insert(dest);
    }

    if context.is_eip4337 {
        if let Some(sender) = context.aa_sender.filter(|addr| *addr != Address::ZERO) {
            ledger.insert(sender);
        }
        if let Some(pm) = context.aa_paymaster.filter(|addr| *addr != Address::ZERO) {
            ledger.insert(pm);
        }
    }

    Ok(())
}

fn lookup_node(graph: &TransactionValueFlow, canonical: Address) -> Result<u32, TvfgBuildError> {
    graph
        .by_address
        .get(&canonical)
        .copied()
        .ok_or(TvfgBuildError::AddressNotInGraph(canonical))
}

fn phase2_aggregate_deltas(graph: &mut TransactionValueFlow) -> Result<(), TvfgBuildError> {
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
        host.delta.retain(|_, delta| !delta.is_zero());
    }

    tracing::debug!(target = "TVFG Phase2", deltas = graph.nodes.values().filter(|n| !n.delta.is_empty()).count());
    Ok(())
}

fn signed_amount_positive(transfer_label: TransferRef, amount: U256) -> Result<I256, TvfgBuildError> {
    amount
        .try_into()
        .map_err(|_| TvfgBuildError::AmountNotRepresentableAsI256(transfer_label))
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

fn phase3_roles_delta_pass(graph: &mut TransactionValueFlow) {
    let mint = graph.mint_source_node_id;
    let burn = graph.burn_sink_node_id;

    for (&node_id, node) in graph.nodes.iter_mut() {
        match node_id {
            id if id == mint => {
                node.role = Role::Source;
            }
            id if id == burn => {
                node.role = Role::Sink;
            }
            _ => {
                let nonzero: Vec<_> = node
                    .delta
                    .iter()
                    .filter(|(_, amt)| !amt.is_zero())
                    .collect();

                if nonzero.is_empty() {
                    node.role = Role::Conduit;
                    continue;
                }

                let all_positive = nonzero.iter().all(|(_, amt)| amt.is_positive());
                let all_negative = nonzero.iter().all(|(_, amt)| amt.is_negative());

                node.role = if all_positive {
                    Role::Source
                } else if all_negative {
                    Role::Sink
                } else {
                    Role::Counterparty
                };
            }
        }
    }

    tracing::debug!(target = "TVFG", phase = 3u8, checkpoint = "delta_roles");
}

fn phase4_identity(
    enriched: &[EnrichedTransfer],
    ctx: &TxContext,
    specification: &ChainSpec,
    graph: &mut TransactionValueFlow,
) -> Result<(), TvfgBuildError> {
    let by_ref = enriched.iter().enumerate().map(|(idx, row)| (row.transfer_ref, idx)).collect::<BTreeMap<_, _>>();

    let mut overlays = BTreeSet::new();

    let staging_nodes: Vec<u32> = graph.nodes.keys().copied().collect();

    for candidate in staging_nodes {
        if candidate == graph.mint_source_node_id || candidate == graph.burn_sink_node_id {
            continue;
        }

        let host = &graph.nodes[&candidate];

        if !host.delta.is_empty() {
            continue;
        }

        if !specification.is_wrapped_native_bytecode(host.canonical_address) {
            continue;
        }

        let mut tag_bucket = BTreeSet::new();
        for lane in graph.edges.iter().filter(|edge| edge.from == candidate || edge.to == candidate) {
            tag_bucket.extend(lane.chain_spec_tags.iter().copied());
            let enrichment_index = by_ref[&lane.transfer_ref];
            tag_bucket.extend(enriched[enrichment_index].chain_spec_tags.iter().copied());
        }

        let has_deposit = tag_bucket.iter().any(|tag| matches!(tag, ChainSpecTag::WrappedNativeDeposit));
        let has_withdraw = tag_bucket.iter().any(|tag| matches!(tag, ChainSpecTag::WrappedNativeWithdraw));

        if !(has_deposit && has_withdraw) {
            continue;
        }

        overlays.insert(candidate);

        append_identity_annotation(candidate, graph, enriched, &by_ref, ctx)?;
    }

    let overlay_count = overlays.len();

    for identity in overlays {
        let pivot = graph.nodes.get_mut(&identity).unwrap();
        // Identity must never overshadow canonical actor crowns (economically meaningless but defensive).
        if pivot.role != Role::Actor {
            pivot.role = Role::Identity;
        }

        graph
            .identities
            .entry(identity)
            .or_insert(IdentityKind::WrappedNative);
    }

    tracing::debug!(
        target = "TVFG Phase4",
        overlays = overlay_count,
        "overlay pass complete"
    );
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
    let mut collateral_lane = None::<alloy_primitives::B256>;

    let mint_logical = graph.mint_source_node_id;

    for edge in graph.edges.iter().filter(|e| e.from == mint_logical || e.to == identity || e.from == identity) {
        if edge.asset == native_lane {
            continue;
        }

        let touches_identity = edge.to == identity || edge.from == identity;
        let mint_spawn = edge.mint || edge.from == mint_logical;

        if mint_spawn && touches_identity {
            gross = gross
                .checked_add(edge.amount)
                .ok_or(TvfgBuildError::DeltaOverflow(edge.transfer_ref))?;

            collateral_lane = Some(edge.asset);

            let _ = enriched
                .get(*by_ref.get(&edge.transfer_ref).unwrap())
                .expect("indexed enrichment row mirrors TVFG spine");
        }
    }

    if let Some(wrapped_lane) = collateral_lane {
        graph.identity_annotations.push(IdentityAnnotation {
            wrapper_node: identity,
            kind: IdentityKind::WrappedNative,
            native_asset: native_lane,
            wrapped_asset: wrapped_lane,
            gross_amount: gross,
        });
    }

    Ok(())
}

fn phase5_actor_resolution(graph: &mut TransactionValueFlow, context: &TxContext) -> Result<(), TvfgBuildError> {
    if context.is_eip4337 {
        let beneficiary = context
            .aa_sender
            .filter(|addr| *addr != Address::ZERO)
            .ok_or(TvfgBuildError::AaMissingSender)?;

        graph.actor = lookup_node(graph, beneficiary)?;
        graph.operator = Some(lookup_node(graph, context.tx_from)?);
        graph.gas_payer = match context
            .aa_paymaster
            .filter(|addr| *addr != Address::ZERO)
            .map(|pm| lookup_node(graph, pm))
        {
            Some(Ok(pm_id)) => pm_id,
            _ => graph.actor,
        };

        if let Some(operator) = graph.operator {
            let role_slot = graph.nodes.get_mut(&operator).unwrap();
            if role_slot.role != Role::Identity {
                role_slot.role = Role::Conduit;
            }
        }
    } else {
        graph.actor = lookup_node(graph, context.tx_from)?;
        graph.operator = None;
        graph.gas_payer = graph.actor;
    }

    graph.nodes.get_mut(&graph.actor).unwrap().role = Role::Actor;

    tracing::debug!(
        target = "TVFG Phase5",
        actor_id = graph.actor,
        operator = graph.operator.map(|_| "Some"),
        "actor resolved",
    );

    Ok(())
}

fn phase_post_actor_promotion(graph: &mut TransactionValueFlow) {
    let actor_anchor = graph.actor;
    let mint_logical = graph.mint_source_node_id;
    let burn_logical = graph.burn_sink_node_id;

    for (&node_id, node) in graph.nodes.iter_mut() {
        if node_id == actor_anchor {
            node.role = Role::Actor;
            continue;
        }

        match node_id {
            id if id == mint_logical => node.role = Role::Source,
            id if id == burn_logical => node.role = Role::Sink,
            _ => {}
        }
    }
}

fn mirror_roles_into_map(graph: &mut TransactionValueFlow) {
    graph.roles.clear();
    for (&node_id, node) in graph.nodes.iter() {
        graph.roles.insert(node_id, node.role);
    }
}

fn phase6_validate(enriched: &[EnrichedTransfer], graph: &TransactionValueFlow) -> Result<(), TvfgBuildError> {
    fail_if_string(validate_delta_conservation(graph))?;
    fail_if_string(validate_edge_bijection(enriched, graph))?;
    fail_if_string(validate_role_health(graph))?;
    fail_if_string(validate_actor_invariants(graph))?;
    fail_if_string(validate_identity_zeros(graph))?;
    Ok(())
}

fn fail_if_string(result: Result<(), String>) -> Result<(), TvfgBuildError> {
    result.map_err(|message| TvfgBuildError::InvariantViolation { phase: 6, message })
}

fn validate_delta_conservation(graph: &TransactionValueFlow) -> Result<(), String> {
    let mut lanes = BTreeSet::new();

    lanes.extend(graph.total_minted.keys().copied());
    lanes.extend(graph.total_burned.keys().copied());
    for node in graph.nodes.values() {
        lanes.extend(node.delta.keys().copied());
    }

    let mint_idx = graph.mint_source_node_id;
    let burn_idx = graph.burn_sink_node_id;

    for lane in lanes {
        let minted_mass = graph.total_minted.get(&lane).copied().unwrap_or(U256::ZERO);
        let burned_mass = graph.total_burned.get(&lane).copied().unwrap_or(U256::ZERO);
        let net_supply = subtract_u256_to_i256(minted_mass, burned_mass)?;

        let ledger = graph
            .nodes
            .values()
            .filter(|node| node.id != mint_idx && node.id != burn_idx)
            .fold(I256::ZERO, |carry, row| {
                carry
                    .checked_add(row.delta.get(&lane).copied().unwrap_or(I256::ZERO))
                    .expect("Δ aggregation guarded earlier")
            });

        if ledger != net_supply {
            return Err(format!(
                "Δ conservation breached for {:?}: Σnodes {:?} mint-burn {:?}",
                lane, ledger, net_supply
            ));
        }
    }

    Ok(())
}

fn subtract_u256_to_i256(lhs: U256, rhs: U256) -> Result<I256, String> {
    match lhs.cmp(&rhs) {
        Ordering::Equal => Ok(I256::ZERO),
        Ordering::Greater => {
            let diff = lhs
                .checked_sub(rhs)
                .ok_or_else(|| format!("subtract overflow mint minus burn"))?;
            I256::try_from(diff).map_err(|_| "lane mass overflow translating to I256".into())
        }
        Ordering::Less => {
            let diff = rhs
                .checked_sub(lhs)
                .ok_or_else(|| format!("subtract overflow burn minus mint"))?;
            let magnitude =
                I256::try_from(diff).map_err(|_| "lane drain overflow translating to I256".to_string())?;
            magnitude
                .checked_neg()
                .ok_or_else(|| "Δ negation overflow".to_string())
        }
    }
}

fn validate_edge_bijection(enriched: &[EnrichedTransfer], graph: &TransactionValueFlow) -> Result<(), String> {
    if enriched.len() != graph.edges.len() {
        return Err(format!(
            "edge cardinalities diverge ingest={} graph={}",
            enriched.len(),
            graph.edges.len()
        ));
    }

    for enriched_row in enriched {
        verify_zero_zero_guard(enriched_row)?;

        let edge_id = graph
            .by_transfer_ref
            .get(&enriched_row.transfer_ref)
            .copied()
            .ok_or_else(|| format!("missing spine edge for {:?}", enriched_row.transfer_ref))?;

        let edge = graph
            .edges
            .get(edge_id as usize)
            .ok_or_else(|| format!("edge ordinal {} stale map", edge_id))?;

        if edge.amount != enriched_row.amount {
            return Err(format!(
                "{:?}: amount divergence edge {} ingest {}",
                enriched_row.transfer_ref, edge.amount, enriched_row.amount
            ));
        }

        if edge.frame_index != enriched_row.frame_index {
            return Err(format!(
                "{:?}: causal index divergence edge {} ingest {}",
                enriched_row.transfer_ref, edge.frame_index, enriched_row.frame_index
            ));
        }
    }

    Ok(())
}

fn verify_zero_zero_guard(enriched_row: &EnrichedTransfer) -> Result<(), String> {
    match (enriched_row.raw_from == Address::ZERO, enriched_row.raw_to == Address::ZERO) {
        (true, true) => Err(format!(
            "{:?} encodes illicit 0→0 mint/burn sentinel collision",
            enriched_row.transfer_ref
        )),
        _ => Ok(()),
    }
}

fn validate_role_health(graph: &TransactionValueFlow) -> Result<(), String> {
    let mint_mark = graph.mint_source_node_id;
    let burn_mark = graph.burn_sink_node_id;

    for node in graph.nodes.values() {
        if graph.roles.get(&node.id).copied() != Some(node.role) {
            return Err(format!(
                "role bookkeeping diverged {:?} {:?} map {:?}",
                node.canonical_address,
                node.role,
                graph.roles.get(&node.id)
            ));
        }

        match node.role {
            Role::Conduit | Role::Identity => {
                if !node.delta.is_empty() {
                    return Err(format!(
                        "{:?}:{:?} must have empty Δ {:?}",
                        node.canonical_address, node.role, node.delta
                    ));
                }
            }
            Role::Source | Role::Sink | Role::Counterparty => {
                if node.id != mint_mark && node.id != burn_mark && node.delta.is_empty() {
                    return Err(format!(
                        "{:?}:{:?} expected nonzero Δ ledger",
                        node.canonical_address, node.role
                    ));
                }
            }
            Role::Actor => {}
        }
    }

    Ok(())
}

fn validate_actor_invariants(graph: &TransactionValueFlow) -> Result<(), String> {
    let actors = graph
        .nodes
        .values()
        .filter(|node| node.role == Role::Actor)
        .count();
    if actors != 1 {
        return Err(format!("expected singular Role::Actor, observed {actors}",));
    }

    let actor_node = graph
        .nodes
        .get(&graph.actor)
        .ok_or_else(|| "actor node id dangling".to_string())?;
    if actor_node.role != Role::Actor {
        return Err("tvfg.actor id does not coincide with Role::Actor node".into());
    }

    Ok(())
}

fn validate_identity_zeros(graph: &TransactionValueFlow) -> Result<(), String> {
    for host in graph.nodes.values().filter(|node| node.role == Role::Identity) {
        if !host.delta.is_empty() {
            return Err(format!(
                "identity {:?} polluted with Δ {:?}",
                host.canonical_address, host.delta
            ));
        }
    }
    Ok(())
}
