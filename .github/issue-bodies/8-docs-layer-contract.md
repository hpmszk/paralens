## Goal
Single source of truth: what each layer guarantees, what is in scope, and what "100% accuracy" means so there are no confusions.

## Tasks
- [ ] **Layer 1 (Boundary + Reconstruction):** Document input (raw tx, logs, traces), output (movements), and assumptions (e.g. which events/traces we parse; fee-on-transfer, selfdestruct, NFT).
- [ ] **Layer 2 (Transfers):** Document 1:1 movement→transfer and transfer_id stability; no compression.
- [ ] **Layer 3 (Flow):** Document aggregation by (address, asset); gross in/out/net; flow_hash; conservation warnings.
- [ ] **Layer 4 (Primitives):** Document current net/gross invariants; after graph work, document "primitives = minimal connected subgraphs"; mutual exclusivity; Unclassified; list of primitive kinds and when each applies.
- [ ] **Accuracy:** Define "working model for any transaction": e.g. "every transfer is classified into exactly one primitive (or Unclassified); no protocol assumptions; deterministic." Document known limitations (e.g. fee-on-transfer requires L1 support; multi-hop requires graph).
- [ ] Add a small "architecture" diagram or table: L0 → L1 → L2 → L3 → L4 with inputs/outputs and invariants.

## Acceptance
- New contributors and users can read the doc and understand what is guaranteed, what is best-effort, and what is out of scope; no conflicting claims about "100% accuracy."

## Labels
`documentation`, `engine`
