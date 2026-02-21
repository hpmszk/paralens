## Goal
Avoid collapsing "share mint," "asset custody," and "internal rebalancing" at a vault into one blob. Support **external boundary** (e.g. user ↔ protocol) vs **internal** (contract-to-contract within protocol) so primitives can be restricted or tagged by boundary.

## Tasks
- [ ] Define notion of **external boundary**: e.g. transfers where at least one of (from, to) is an EOA or a configured "user" set; or transfers crossing a configured protocol boundary.
- [ ] Option A: Run existing detectors only on **external** transfers (or only form primitives that include at least one external transfer). Option B: Tag primitives as "external" vs "internal" based on whether they involve boundary-crossing transfers.
- [ ] Make boundary configurable (e.g. list of protocol vault addresses = internal, or "EOA = external").
- [ ] Add tests: vault deposit + share mint + internal move → at least two distinct primitives or tags (e.g. user MultiAssetInflow vs internal MultiAssetOutflow), not one collapsed blob.

## Acceptance
- Protocol internal accounting does not collapse into a single MultiAsset* when external boundary is configured; optional and non-breaking for current "no boundary" mode.

## Labels
`layer-4`, `primitives`, `engine`
