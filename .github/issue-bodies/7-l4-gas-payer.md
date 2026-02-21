## Goal
In meta-txs, relayer pays gas and may receive refund. That flow must not be merged with the user's swap/primitive so we don't misclassify (e.g. "Exchange" including gas refund).

## Tasks
- [ ] Tag or identify **gas payer**: e.g. `tx.from` from raw tx as "relayer" when doing meta-tx detection (or accept config: "gas payer = address X").
- [ ] When forming primitives, either: (a) exclude transfers where both endpoints are "internal" to relayer (e.g. relayer → user, user → relayer) from user-side primitives, or (b) form separate primitives for "relayer flow" vs "user flow" when they are disconnected in the transfer graph.
- [ ] Rely on transfer graph (see L4 transfer graph issue): if relayer and user are in different connected components, they already get separate primitives; document and add test for meta-tx (relayer pays, user swaps, optional refund).
- [ ] Add test: relayer pays gas, user performs swap, optional refund → user sees only swap-related primitives; relayer sees only gas/refund-related primitives (or Unclassified).

## Acceptance
- Gas refund does not get merged into user's Exchange (or other) primitive when gas payer is identifiable; no regression when gas payer == user.

## Labels
`layer-4`, `primitives`, `engine`
