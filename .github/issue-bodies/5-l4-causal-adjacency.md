## Goal
Flash loan and swap (and other composed behaviors) are structurally linked. Layer 4 should expose **causal adjacency** (ordering or explicit links) so Layer 5 can do MEV/flash-loan detection without re-deriving structure.

## Tasks
- [ ] After forming primitives over connected subgraphs (see issue for transfer graph), assign a **canonical order** to primitives (e.g. by min execution_index of their transfers, or by topological order in transfer graph).
- [ ] Optionally: add **primitive links** (e.g. "Primitive A precedes B" or "A and B share address and execution order") so that "loan" and "swap" can be identified as adjacent in the same flow.
- [ ] Document format for downstream (Layer 5): how to read ordering or links for MEV/flash-loan bundling.
- [ ] Add test: borrow → swap → repay produces ordered primitives (e.g. RoundTripSameAsset, Exchange, …) with detectable adjacency.

## Acceptance
- Layer 5 can determine "this RoundTripSameAsset (loan) and this Exchange are causally adjacent" from Layer 4 output without re-parsing transfers.

## Dependencies
- Depends on L4 transfer graph (connected subgraphs) being implemented.

## Labels
`layer-4`, `primitives`, `engine`
