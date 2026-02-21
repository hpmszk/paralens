## Goal
Fix over-reliance on net balance only: primitives must be formed from **connected components (or minimal connected subgraphs)** in the transfer graph, not only from net/gross per (address, asset). This addresses:
- **Category 1:** Parallel independent behaviors at same address no longer merged into one primitive.
- **Category 2:** Multi-hop/router structure can be preserved per subgraph.
- **Category 4:** Partial asset cycles (e.g. +100, -60, -40) can be split by cycle structure instead of one RoundTripSameAsset.
- **Category 11:** Zero-net address with two distinct swaps can yield two Exchange-like primitives instead of two RoundTripSameAsset.

## Tasks
- [ ] Define **transfer graph**: nodes = addresses (or (address, asset)?), directed edges = transfers (from, to, asset, amount). Optionally weight or label by execution_index.
- [ ] Implement **connectivity**: e.g. two transfers are in same component if they share an address (or share address+asset for asset-specific view). Partition transfers into connected components (or minimal subgraphs satisfying invariants).
- [ ] Redefine or add **graph-aware detectors**: run existing invariant checks (Mint, Burn, Exchange, RoundTrip, etc.) **per connected component** (or per minimal subgraph), so each primitive owns a subset of transfers that is connected.
- [ ] For net-zero (address, asset) with multiple in/out flows: add **cycle detection** or flow decomposition so we can emit multiple primitives (e.g. two cycles → two RoundTrip or two "swap" units) instead of one.
- [ ] Preserve **mutual exclusivity** and **full coverage**: every transfer in at most one primitive; optional Unclassified for unclaimed.
- [ ] Add tests: same-address parallel behaviors → separate primitives; multi-hop path; partial cycles; two swaps net zero → two structural units.

## Acceptance
- Primitives correspond to minimal connected subgraphs satisfying invariant rules, not only net buckets.
- No merging of structurally independent flows at the same address.
- Path/topology is preserved where needed for Layer 5 (multi-hop, MEV).

## Labels
`layer-4`, `primitives`, `engine`, `graph`
