#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use crate::l1_evidence::Evidence;
use alloy_primitives::Address;

use crate::l2_ledger::tvfg::{NodeId, TVFG};
use crate::l3_structure::attribution::{attribution_context_from_evidence, AttributionContext};
use crate::l3_structure::primitives::{
    detect_structural_primitives_with_passive, StructuralPrimitive, StructuralPrimitiveKind,
};
use crate::l3_structure::route_synthesis;
use crate::l3_structure::scope_tree::{build_scope_tree, ScopeKind, ScopeTree};
use crate::registry::{is_infrastructure_role, ContractRole, EventSemantic, RegistryResolver};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum L3UnsupportedReason {
    MultiUserOperationUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
    AAEntryPointUnregistered,
    BridgeRemoteEvidenceRequired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L3StructuralQuality {
    pub origin_uncertainty_present: bool,
    pub structural_coverage_numerator: usize,
    pub structural_coverage_denominator: usize,
    pub unsupported_reasons: BTreeSet<L3UnsupportedReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L3Structure {
    pub attribution: AttributionContext,
    pub scopes: ScopeTree,
    pub primitives: Vec<StructuralPrimitive>,
    pub non_value_events: Vec<crate::l1_evidence::OpaqueNonValueEvent>,
    pub quality: L3StructuralQuality,
}

/// A registry resolver that knows nothing. Used by the registry-free
/// `build_l3_structure` entry point and in tests where contract roles are
/// irrelevant. All resolution methods return empty evidence.
struct NoRegistry;

impl RegistryResolver for NoRegistry {
    fn resolve_contract(
        &self,
        _chain_id: u64,
        _address: Address,
        _at_block: u64,
    ) -> Vec<crate::registry::RegistryEvidenceRef> {
        Vec::new()
    }
    fn resolve_event(
        &self,
        _chain_id: u64,
        _log: &crate::reconstruction::attribution::AttributedLog,
        _at_block: u64,
    ) -> Vec<crate::registry::RegistryEvidenceRef> {
        Vec::new()
    }
    fn resolve_selector(
        &self,
        _chain_id: u64,
        _frame: &crate::reconstruction::attribution::ExecutionFrame,
        _at_block: u64,
    ) -> Vec<crate::registry::RegistryEvidenceRef> {
        Vec::new()
    }
    fn resolve_asset(
        &self,
        _chain_id: u64,
        _asset_id: crate::reconstruction::AssetId,
        _at_block: u64,
    ) -> Vec<crate::registry::RegistryEvidenceRef> {
        Vec::new()
    }
    fn resolve_factory_child(
        &self,
        _chain_id: u64,
        _parent: Address,
        _child: Address,
        _codehash: Option<alloy_primitives::B256>,
        _at_block: u64,
    ) -> Vec<crate::registry::RegistryEvidenceRef> {
        Vec::new()
    }
}

/// Registry-free L3 build. Actor election cannot exclude infrastructure by role,
/// so prefer [`build_l3_structure_with_registry`] in production.
#[must_use]
pub fn build_l3_structure(evidence: &Evidence, tvfg: &TVFG) -> L3Structure {
    build_l3_structure_with_registry(evidence, tvfg, &NoRegistry)
}

/// L3 build with a registry resolver, enabling role-based actor exclusion.
#[must_use]
pub fn build_l3_structure_with_registry(
    evidence: &Evidence,
    tvfg: &TVFG,
    resolver: &dyn RegistryResolver,
) -> L3Structure {
    let mut attribution = attribution_context_from_evidence(evidence);
    let chain_id = evidence.tx.chain_id;
    let block = evidence.tx.block_number;
    attribution.operating_subject =
        compute_operating_subject(&attribution, tvfg, resolver, chain_id, block);
    // A `tx.to` that is pure infrastructure (public router/aggregator) — or an
    // unregistered pass-through conduit that re-dispatches value but keeps a
    // zero net position (an aggregator swap router) — is never the beneficiary;
    // drop it so actor election falls back to the signer (the user who called the
    // router) rather than the router itself.
    if attribution.tx_to.is_some_and(|to| {
        is_infrastructure_address(resolver, chain_id, block, to)
            || tx_to_is_zero_net_conduit(tvfg, to)
    }) {
        attribution.beneficiary_candidates.clear();
        attribution.tx_to_is_infrastructure = true;
    }
    let mut scopes = build_scope_tree(tvfg);
    rank_scope_actor_candidates(&mut scopes, tvfg, &attribution, resolver, chain_id, block);
    let passive_nodes = passive_node_set(tvfg, &evidence.logs, resolver, chain_id, block);
    let mut primitives = detect_structural_primitives_with_passive(tvfg, &scopes, &passive_nodes);
    let mut next_id = primitives
        .iter()
        .map(|primitive| primitive.id)
        .max()
        .map_or(0, |id| id.saturating_add(1));
    route_synthesis::synthesize_actor_swap_routes(&mut primitives, &mut next_id, tvfg, &scopes);
    for primitive in &primitives {
        if primitive.kind == StructuralPrimitiveKind::Residual {
            continue;
        }
        if let Some(scope) = scopes.scopes.get_mut(&primitive.scope_id) {
            if let ScopeKind::ClosedValueSystem { primitive: slot } = &mut scope.kind {
                if slot.is_none() {
                    *slot = Some(primitive.id);
                }
            }
        }
    }
    let covered_edges: BTreeSet<u32> = scopes.edge_to_leaf.keys().copied().collect();
    let origin_uncertainty_present = tvfg
        .edges
        .iter()
        .any(|edge| edge.provenance.origin_uncertain);
    L3Structure {
        attribution,
        scopes,
        primitives,
        non_value_events: evidence.non_value_events.clone(),
        quality: L3StructuralQuality {
            origin_uncertainty_present,
            structural_coverage_numerator: covered_edges.len(),
            structural_coverage_denominator: tvfg.edges.len(),
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

/// Nodes that are passive infrastructure (pools, fee collectors, wrappers,
/// vaults). Used by L3 primitive detection to tell a flash-swap arbitrage's
/// pool-to-pool passthrough apart from a conduit swap's delivery to an economic
/// end-user. Mirrors `is_passive_profit_role` in the L4 cyclic-arbitrage
/// detector.
///
/// A node qualifies two ways:
/// 1. Its address resolves to a passive contract role in the registry.
/// 2. It emitted a pool-side `Swap` event. The registry enumerates AMM `Swap`
///    event signatures generically but not individual pool addresses, so this
///    catches the common case of an unregistered pool that is nonetheless a pool
///    by virtue of the swap event it emits.
fn passive_node_set(
    tvfg: &TVFG,
    logs: &[crate::reconstruction::attribution::AttributedLog],
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
) -> BTreeSet<NodeId> {
    let mut passive: BTreeSet<NodeId> = tvfg
        .nodes
        .values()
        .filter(|node| {
            contract_role_of(resolver, chain_id, block, node.address)
                .is_some_and(is_passive_pool_role)
        })
        .map(|node| node.id)
        .collect();

    for log in logs {
        let emits_swap = resolver
            .resolve_event(chain_id, log, block)
            .iter()
            .filter_map(|evidence| resolver.event_semantic(evidence))
            .any(|semantic| semantic == EventSemantic::Swap);
        if emits_swap {
            if let Some(node_id) = tvfg.by_address.get(&log.address) {
                passive.insert(*node_id);
            }
        }
    }

    passive
}

fn is_passive_pool_role(role: ContractRole) -> bool {
    matches!(
        role,
        ContractRole::Pool
            | ContractRole::FeeCollector
            | ContractRole::Wrapper
            | ContractRole::Vault
    )
}

/// Resolve an address to its highest-confidence registered contract role.
fn contract_role_of(
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
    address: Address,
) -> Option<ContractRole> {
    resolver
        .resolve_contract(chain_id, address, block)
        .iter()
        .find_map(|evidence| resolver.contract_role(evidence))
}

fn is_infrastructure_address(
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
    address: Address,
) -> bool {
    contract_role_of(resolver, chain_id, block, address)
        .as_ref()
        .is_some_and(is_infrastructure_role)
}

/// True when `tx.to` re-dispatches value (has an outgoing edge) but nets to zero
/// across the whole transaction — a pure pass-through conduit (e.g. an aggregator
/// swap router that pulls the user's input and forwards the output), as opposed to
/// an operating contract (MEV bot / DCA / private executor) which keeps a non-zero
/// net position. The TVFG builder zero-prunes node deltas, so an empty delta map
/// means a net-zero address.
fn tx_to_is_zero_net_conduit(tvfg: &TVFG, to: Address) -> bool {
    let Some(node_id) = tvfg.by_address.get(&to) else {
        // `tx.to` never appears as a value holder in the graph — it only
        // orchestrates (e.g. an aggregator router that calls `transferFrom` to
        // move the user's funds without ever custodying them). It cannot be the
        // economic beneficiary.
        return true;
    };
    let dispatches_value = tvfg.edges.iter().any(|edge| edge.from == *node_id);
    let nets_zero = tvfg
        .nodes
        .get(node_id)
        .is_some_and(|node| node.delta.is_empty());
    dispatches_value && nets_zero
}

/// Determine the operating contract for the transaction: `tx.to` when it is a
/// non-infrastructure contract that *re-dispatches* value (has at least one
/// outgoing value edge) **and retains a non-zero net position**. A pure recipient
/// (a plain transfer target), a public router/aggregator, or a zero-net pass-through
/// conduit is excluded, leaving the signer as the actor in those cases.
fn compute_operating_subject(
    attribution: &AttributionContext,
    tvfg: &TVFG,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
) -> Option<Address> {
    let to = attribution.tx_to?;
    if is_infrastructure_address(resolver, chain_id, block, to) {
        return None;
    }
    // A conduit re-dispatches value but keeps nothing (zero net) — not an operating
    // contract; leave the signer as the actor.
    if tx_to_is_zero_net_conduit(tvfg, to) {
        return None;
    }
    let node_id = tvfg.by_address.get(&to)?;
    let dispatches_value = tvfg.edges.iter().any(|edge| edge.from == *node_id);
    dispatches_value.then_some(to)
}

/// Rank actor candidates so the economic actor wins `.first()`.
///
/// Three layered rules, applied per scope:
/// 1. **Demote infrastructure & zero-delta candidates.** Any address registered
///    as a router/pool/manager/hook/aggregator/etc., or with no net delta across
///    any lane (pure relays), is moved below real economic participants. This is
///    what keeps an unattributed V4 hook or LP pool from winning on a clean
///    two-sided delta.
/// 2. **Boost the operating contract.** When `tx.to` is a *non-infrastructure*
///    contract (an MEV bot, a DCA executor, a private settlement contract), the
///    EOA only triggers it — the contract is the economic operator, so it is
///    moved to the front ahead of the EOA and any intermediary.
/// 3. **Otherwise boost the authority (EOA).** For ordinary user transactions
///    where `tx.to` is infrastructure (a public router/aggregator), the user
///    `tx.from` is the actor.
fn rank_scope_actor_candidates(
    scopes: &mut ScopeTree,
    tvfg: &TVFG,
    attribution: &AttributionContext,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
) {
    let authority = attribution
        .authority_subject
        .unwrap_or(attribution.tx_signer);

    // The operating contract (computed once in `build_l3_structure_with_registry`).
    let operating = attribution.operating_subject;

    let has_nonzero_delta = |addr: &Address| -> bool {
        tvfg.by_address
            .get(addr)
            .and_then(|id| tvfg.nodes.get(id))
            .is_some_and(|n| !n.delta.is_empty())
    };

    for scope in scopes.scopes.values_mut() {
        // Rule 1: stable-partition real economic participants ahead of
        // infrastructure / zero-delta candidates.
        let mut keep = Vec::new();
        let mut demote = Vec::new();
        for candidate in scope.actor_candidates.drain(..) {
            let is_infra = is_infrastructure_address(resolver, chain_id, block, candidate);
            if !is_infra && has_nonzero_delta(&candidate) {
                keep.push(candidate);
            } else {
                demote.push(candidate);
            }
        }
        keep.extend(demote);
        scope.actor_candidates = keep;

        // Rules 2 & 3: boost the operating contract if present in this scope,
        // otherwise the authority EOA. The first matching boost takes the front.
        for boost in [operating, Some(authority)].into_iter().flatten() {
            if let Some(index) = scope
                .actor_candidates
                .iter()
                .position(|candidate| *candidate == boost)
            {
                let actor = scope.actor_candidates.remove(index);
                scope.actor_candidates.insert(0, actor);
                break;
            }
        }
    }
}
