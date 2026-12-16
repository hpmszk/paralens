//! TEST-L3-SCOPE-* — scope tree structure (`tests/docs/L3_TESTING.md` §3.1–§3.2).

use paralens_txn::l2_ledger::tvfg::TVFG;
use paralens_txn::l3_structure::{
    build_initial_scope_tree, build_scope_tree, ScopeKind, ScopeStatus, ScopeTree,
};

use super::common::{
    addr_byte, evidence_from_parts, minimal_tx, movement_erc20_log_frame, movement_trace_frame,
    movement_trace_no_frame, tvfg,
};
use paralens_txn::reconstruction::AssetId;

fn scopes_for(tvfg: &TVFG) -> ScopeTree {
    build_scope_tree(tvfg)
}

fn count_ordered_components(tree: &ScopeTree) -> usize {
    tree.scopes
        .values()
        .filter(|s| matches!(s.kind, ScopeKind::OrderedComponent { .. }))
        .count()
}

/// **TEST-L3-SCOPE-001** — root is scope `0`, whole transaction, no parent.
#[test]
fn test_l3_scope_001_root_always_present() {
    let evidence = evidence_from_parts(
        minimal_tx(0xC0, 1),
        vec![movement_erc20_log_frame(
            1,
            addr_byte(0x01),
            addr_byte(0x02),
            addr_byte(0xDD),
            1,
            0,
            0,
            3,
        )],
        Vec::new(),
    );
    let tree = scopes_for(&tvfg(&evidence));
    let root = tree.scopes.get(&tree.root).expect("root");
    assert_eq!(tree.root, 0);
    assert_eq!(root.kind, ScopeKind::WholeTransaction);
    assert!(root.parent.is_none());
}

/// **TEST-L3-SCOPE-002** — `edge_to_leaf` is a bijection from edge ids (G8 at scope layer).
#[test]
fn test_l3_scope_002_every_edge_exactly_one_leaf_scope() {
    let evidence = evidence_from_parts(
        minimal_tx(0xC1, 1),
        vec![
            movement_erc20_log_frame(1, addr_byte(1), addr_byte(2), addr_byte(0xD0), 1, 0, 0, 5),
            movement_trace_frame(2, addr_byte(2), addr_byte(3), AssetId::NativeEth, 1, 1, 7),
            movement_trace_no_frame(3, addr_byte(9), addr_byte(8), AssetId::NativeEth, 2, 2),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let n = t.edges.len();
    let tree = scopes_for(&t);
    assert_eq!(tree.edge_to_leaf.len(), n);
    for eid in 0..n as u32 {
        let leaf = tree
            .edge_to_leaf
            .get(&eid)
            .unwrap_or_else(|| panic!("edge {eid} missing from edge_to_leaf"));
        assert!(
            tree.scopes[leaf].edge_ids.contains(&eid),
            "edge {eid} maps to scope {leaf}, but that scope does not own it"
        );
    }
}

/// **TEST-L3-SCOPE-003** — decomposition leaves are not blindly “`children.is_empty()`” for every
/// `edge_to_leaf` value (`FrameSubtree` may still list singleton edges while hosting an
/// `OrderedComponent` child). We assert structural rules that always hold:
/// - **`OrderedComponent` scopes are always leaves** (no subtree children).
/// - **Root may hold both** framed children and direct `edge_ids` for movements with `frame_index: None`.
/// - **`FrameSubtree` that only carries edges (no OrderedComponent partitioning)** stays childless until children are injected.
#[test]
fn test_l3_scope_003_leaf_structure_rules() {
    let alice = addr_byte(0xA1);
    let bob = addr_byte(0xB1);
    let carol = addr_byte(0xC1);
    let dai = addr_byte(0xD6);
    let usdc_t = addr_byte(0xD7);
    let fr = 50usize;

    // Hybrid root: one framed ERC-20 + one entirely unanchored native leg (realistic blended tx).
    let evidence_hybrid = evidence_from_parts(
        minimal_tx(0xF0, 1),
        vec![
            movement_erc20_log_frame(1, alice, bob, usdc_t, 100, 0, 0, fr),
            movement_trace_no_frame(
                2,
                addr_byte(0x99),
                addr_byte(0x88),
                AssetId::NativeEth,
                1,
                1,
            ),
        ],
        Vec::new(),
    );
    let tree_h = scopes_for(&tvfg(&evidence_hybrid));
    let root_h = &tree_h.scopes[&tree_h.root];
    assert!(
        !root_h.children.is_empty()
            && !root_h.edge_ids.is_empty()
            && tree_h.edge_to_leaf.values().any(|&l| l == tree_h.root),
        "root may simultaneously parent frame scopes and attach unframed edges"
    );

    // OC scopes are decomposition leaves — never parents in the segmentation tree.
    for s in tree_h.scopes.values() {
        if matches!(s.kind, ScopeKind::OrderedComponent { .. }) {
            assert!(
                s.children.is_empty(),
                "OrderedComponent scope {} must have no subtree children",
                s.id
            );
        }
    }

    // Frame that yields both an OrderedComponent partition and one leftover singleton edge on the
    // frame scope: owning scope is not childless yet still appears in edge_to_leaf.
    let evidence_mixed_frame = evidence_from_parts(
        minimal_tx(0xF1, 1),
        vec![
            movement_erc20_log_frame(210, alice, bob, dai, 1, 0, 0, fr),
            movement_erc20_log_frame(211, bob, carol, dai, 2, 1, 1, fr),
            movement_trace_frame(
                212,
                addr_byte(0xF3),
                addr_byte(0xF4),
                AssetId::NativeEth,
                1,
                2,
                fr,
            ),
        ],
        Vec::new(),
    );
    let t_m = tvfg(&evidence_mixed_frame);
    let tree_m = scopes_for(&t_m);
    let native_edge = t_m
        .edges
        .iter()
        .filter(|e| e.asset_kind == paralens_txn::l2_ledger::tvfg::AssetKind::Native)
        .map(|e| e.id)
        .next()
        .expect("fixture includes native leg");
    let frame_leaf_for_native = tree_m.edge_to_leaf[&native_edge];
    let holder = &tree_m.scopes[&frame_leaf_for_native];
    assert!(
        holder.edge_ids.contains(&native_edge),
        "singleton edge stays on owning frame scope edge_ids until partitioned"
    );
    assert!(
        !holder.children.is_empty(),
        "frame scope simultaneously references OrderedComponent partitions and stray edges via children linkage"
    );
    assert!(
        matches!(holder.kind, ScopeKind::FrameSubtree { root } if root == fr),
        "holder must remain the originating frame subtree"
    );
}

/// **TEST-L3-SCOPE-004** — Uniswap-style two ERC-20 legs in one frame share one frame leaf scope
/// (no `OrderedComponent` because the two legs are different assets / disconnected components).
#[test]
fn test_l3_scope_004_same_frame_swap_two_legs_one_frame_leaf() {
    let alice = addr_byte(0xA1);
    let pool = addr_byte(0xB0);
    let usdc = addr_byte(0xC0);
    let weth = addr_byte(0xC1);
    let pair_frame = 99usize;
    let evidence = evidence_from_parts(
        minimal_tx(0xC3, 1),
        vec![
            movement_erc20_log_frame(10, alice, pool, usdc, 400, 0, 0, pair_frame),
            movement_erc20_log_frame(11, pool, alice, weth, 1, 1, 1, pair_frame),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let tree = scopes_for(&t);
    assert_eq!(t.edges.len(), 2);
    let leaf0 = tree.edge_to_leaf[&0];
    let leaf1 = tree.edge_to_leaf[&1];
    assert_eq!(
        leaf0, leaf1,
        "same-frame disjoint ERC-20 components must remain under one frame subtree"
    );
    assert!(matches!(
        tree.scopes[&leaf0].kind,
        ScopeKind::FrameSubtree { root } if root == pair_frame
    ));
}

/// **TEST-L3-SCOPE-005** — borrow and repay at different frames produce different frame subtree
/// leaf scopes at L3 (no erroneous merge).
#[test]
fn test_l3_scope_005_cross_frame_edges_not_merged_at_frame_scope() {
    let vault = addr_byte(0x70);
    let user = addr_byte(0x71);
    let usdc = addr_byte(0x80);
    let borrow_frame = 5usize;
    let repay_frame = 10usize;
    let evidence = evidence_from_parts(
        minimal_tx(0xC4, 1),
        vec![
            movement_trace_frame(1, vault, user, AssetId::Erc20(usdc), 500, 0, borrow_frame),
            movement_trace_frame(2, user, vault, AssetId::Erc20(usdc), 500, 1, repay_frame),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let initial = build_initial_scope_tree(&t);
    assert_ne!(
        initial.edge_to_leaf[&0], initial.edge_to_leaf[&1],
        "initial frame pass must keep borrow vs repay in distinct frame scopes"
    );
    let tree = scopes_for(&t);
    assert_eq!(
        tree.edge_to_leaf[&0], tree.edge_to_leaf[&1],
        "cross-frame pass must migrate borrow vs repay into one ClosedValueSystem"
    );
    assert!(matches!(
        tree.scopes[&tree.edge_to_leaf[&0]].kind,
        ScopeKind::ClosedValueSystem { .. }
    ));
}

#[test]
fn cross_frame_swap_scope_preserves_atomic_pair() {
    let user = addr_byte(0x72);
    let pool = addr_byte(0x73);
    let treasury = addr_byte(0x74);
    let usdc = addr_byte(0x81);
    let weth = addr_byte(0x82);
    let evidence = evidence_from_parts(
        minimal_tx(0xD0, 1),
        vec![
            movement_trace_frame(10, user, pool, AssetId::Erc20(usdc), 1_000, 0, 100),
            movement_trace_frame(11, pool, treasury, AssetId::Erc20(usdc), 3, 1, 101),
            movement_trace_frame(12, pool, user, AssetId::Erc20(weth), 10, 2, 102),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let initial = build_initial_scope_tree(&t);
    assert_ne!(initial.edge_to_leaf[&0], initial.edge_to_leaf[&2]);

    let tree = scopes_for(&t);
    let leaf = tree.edge_to_leaf[&0];
    assert_eq!(leaf, tree.edge_to_leaf[&2]);
    assert_ne!(leaf, tree.edge_to_leaf[&1]);
    assert!(matches!(
        tree.scopes[&leaf].kind,
        ScopeKind::ClosedValueSystem { .. }
    ));
    assert_eq!(tree.scopes[&leaf].edge_ids, [0, 2].into_iter().collect());
}

/// **TEST-L3-SCOPE-006** — every scope carrying edges has actor candidates unless both endpoints
/// are mint/burn sentinels (**[GAP]** path — exercised below with a deliberate synthetic sentinel↔sentinel edge).
#[test]
fn test_l3_scope_006_actor_candidates_non_empty_typical_edges() {
    let evidence = evidence_from_parts(
        minimal_tx(0xC5, 1),
        vec![
            movement_erc20_log_frame(
                1,
                addr_byte(0x11),
                addr_byte(0x22),
                addr_byte(0x33),
                10,
                0,
                0,
                8,
            ),
            movement_trace_frame(
                2,
                addr_byte(0x22),
                addr_byte(0x11),
                AssetId::NativeEth,
                1,
                1,
                8,
            ),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let tree = scopes_for(&t);
    for s in tree.scopes.values() {
        if s.edge_ids.is_empty() {
            continue;
        }
        assert!(
            !s.actor_candidates.is_empty(),
            "scope {:?} owns edges {:?} but has empty actor_candidates",
            s.kind,
            s.edge_ids
        );
    }
}

/// **TEST-L3-SCOPE-006 [GAP]** — mint_source→burn_sink is the degenerate endpoint case with **no**
/// actor addresses; normalization still builds a coherent scope tree segment.
///
/// Cannot arise from realistic ERC-20 `Transfer` logs (mint/burn use `_address(0)`, not sentinel
/// node ids); this asserts current `actor_candidates` behavior for tooling / future composition.
#[test]
fn test_l3_scope_006_gap_actor_candidates_empty_when_only_sentinel_endpoints() {
    let evidence = evidence_from_parts(
        minimal_tx(0xCF, 1),
        vec![movement_trace_frame(
            901,
            paralens_txn::l2_ledger::MINT_SOURCE_ADDRESS,
            paralens_txn::l2_ledger::BURN_SINK_ADDRESS,
            AssetId::Erc20(addr_byte(0xAB)),
            1,
            0,
            31,
        )],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let tree = scopes_for(&t);
    let frame_scope_leaf = tree.edge_to_leaf[&0];
    let sc = &tree.scopes[&frame_scope_leaf];
    assert!(
        sc.edge_ids.len() <= 1,
        "fixture is single sentinel→sentinel edge on one frame"
    );
    assert!(
        sc.actor_candidates.is_empty(),
        "[GAP documented] sentinel→sentinel has no externally attributable actor address"
    );
}

/// **TEST-L3-SCOPE-007** — `OrderedComponent` only when a multi-edge contiguous component exists;
/// singleton frame edges attach directly to `FrameSubtree` leaves without an OC wrapper.
#[test]
fn test_l3_scope_007_ordered_component_requires_two_edges() {
    let t_only = tvfg(&evidence_from_parts(
        minimal_tx(0xC6, 1),
        vec![movement_erc20_log_frame(
            1,
            addr_byte(1),
            addr_byte(2),
            addr_byte(0xD2),
            1,
            0,
            0,
            42,
        )],
        Vec::new(),
    ));
    assert_eq!(
        count_ordered_components(&scopes_for(&t_only)),
        0,
        "single-edge frame must not create OrderedComponent"
    );

    let a = addr_byte(0xA0);
    let b = addr_byte(0xB0);
    let c = addr_byte(0xC5);
    let tok = addr_byte(0xD3);
    let fr = 77usize;
    let t_two = tvfg(&evidence_from_parts(
        minimal_tx(0xC7, 1),
        vec![
            movement_erc20_log_frame(20, a, b, tok, 10, 0, 0, fr),
            movement_erc20_log_frame(21, b, c, tok, 10, 1, 1, fr),
        ],
        Vec::new(),
    ));
    assert_eq!(
        count_ordered_components(&scopes_for(&t_two)),
        1,
        "two-edge connected contiguous ERC-20 chain must form exactly one OrderedComponent"
    );
}

/// **TEST-L3-SCOPE-008** — non-contiguous multi-edge connected component ⇒ no `OrderedComponent`;
/// frame scope becomes `Candidate` and edges stay on the frame subtree leaf.
#[test]
fn test_l3_scope_008_non_contiguous_component_not_ordered() {
    let alice = addr_byte(0xA2);
    let bob = addr_byte(0xB2);
    let pool = addr_byte(0xB3);
    let x = addr_byte(0xE1);
    let y = addr_byte(0xE2);
    let x2 = addr_byte(0xE3);
    let y2 = addr_byte(0xE4);
    let usdc = addr_byte(0xD4);
    let dai = addr_byte(0xD5);
    let fr = 88usize;

    let evidence = evidence_from_parts(
        minimal_tx(0xC8, 1),
        vec![
            // USDC triangle legs at execution indices 0,2,4
            movement_erc20_log_frame(30, alice, pool, usdc, 100, 0, 0, fr),
            movement_erc20_log_frame(31, x, y, dai, 1, 1, 1, fr),
            movement_erc20_log_frame(32, pool, bob, usdc, 100, 2, 2, fr),
            movement_erc20_log_frame(33, x2, y2, dai, 1, 3, 3, fr),
            movement_erc20_log_frame(34, bob, alice, usdc, 100, 4, 4, fr),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let tree = scopes_for(&t);
    assert_eq!(
        count_ordered_components(&tree),
        0,
        "non-contiguous connected component must not become OrderedComponent"
    );
    let leaf = tree.edge_to_leaf[&0];
    assert!(
        matches!(tree.scopes[&leaf].kind, ScopeKind::FrameSubtree { root } if root == fr),
        "all edges in this synthetic frame must hang off the FrameSubtree leaf"
    );
    assert_eq!(
        tree.scopes[&leaf].status,
        ScopeStatus::Candidate,
        "non-contiguity marks the owning frame subtree as Candidate"
    );
}

/// **TEST-L3-SCOPE-009** — borrowed vs repaid ERC-20 legs on different frames map to distinct
/// segmentation leaves while `WholeTransaction.root` retains **no** direct `edge_ids` when every
/// edge is frame-anchored.
#[test]
fn test_l3_scope_009_flash_borrow_and_repay_separate_leaf_scopes_synthetic() {
    let vault = addr_byte(0x7A);
    let user = addr_byte(0x7B);
    let mid = addr_byte(0x7C);
    let other = addr_byte(0x7D);
    let usdc = addr_byte(0xF0);

    let f_borrow = 400usize;
    let f_bridge = 500usize;
    let f_repay = 401usize;

    let evidence = evidence_from_parts(
        minimal_tx(0xC9, 1),
        vec![
            // Edge 0: borrow — distinct frame matching “edge 0 / borrow frame” wording
            movement_trace_frame(700, vault, user, AssetId::Erc20(usdc), 999, 0, f_borrow),
            // Edge 1: unrelated bridge forcing edge ids 0 vs 2 rather than consecutive borrow/repay
            movement_trace_frame(
                701,
                mid,
                other,
                AssetId::Erc20(addr_byte(0xEE)),
                1,
                1,
                f_bridge,
            ),
            // Edge 2: repay — different frame matching “borrow / repay frame split” invariant
            movement_trace_frame(702, user, vault, AssetId::Erc20(usdc), 999, 2, f_repay),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let initial = build_initial_scope_tree(&t);
    assert_ne!(
        initial.edge_to_leaf[&0], initial.edge_to_leaf[&2],
        "initial frame pass must keep flash borrow and repay separated"
    );
    let tree = scopes_for(&t);
    assert!(
        tree.scopes[&tree.root].edge_ids.is_empty(),
        "all edges anchored to frames must be claimed beneath frame scopes, not listed on root"
    );
    assert_eq!(
        tree.edge_to_leaf[&0], tree.edge_to_leaf[&2],
        "cross-frame pass must move borrow and repay into the same ClosedValueSystem"
    );
    let flash_scope = &tree.scopes[&tree.edge_to_leaf[&0]];
    assert!(matches!(
        flash_scope.kind,
        ScopeKind::ClosedValueSystem { .. }
    ));
    assert!(flash_scope.edge_ids.contains(&0));
    assert!(flash_scope.edge_ids.contains(&2));
    assert!(
        flash_scope.edge_ids.contains(&1),
        "envelope ClosedValueSystem must cover the full execution window between borrow and repay"
    );
    assert_eq!(
        tree.edge_to_leaf.len(),
        t.edges.len(),
        "edge_to_leaf must cover every tvfg edge"
    );
}

#[test]
fn cross_frame_exchange_pair_is_preserved_as_atomic_leaf() {
    let user = addr_byte(0x81);
    let pool = addr_byte(0x82);
    let token_a = addr_byte(0xA1);
    let token_b = addr_byte(0xA2);

    let evidence = evidence_from_parts(
        minimal_tx(0xCA, 1),
        vec![
            movement_trace_frame(800, user, pool, AssetId::Erc20(token_a), 100, 0, 600),
            movement_trace_frame(801, pool, user, AssetId::Erc20(token_b), 200, 1, 601),
        ],
        Vec::new(),
    );
    let t = tvfg(&evidence);
    let tree = scopes_for(&t);

    let leaf = tree.edge_to_leaf[&0];
    assert_eq!(leaf, tree.edge_to_leaf[&1]);
    let scope = &tree.scopes[&leaf];
    assert!(matches!(
        scope.kind,
        ScopeKind::ClosedValueSystem { primitive: None }
    ));
    assert_eq!(scope.edge_ids, [0, 1].into_iter().collect());
}
