## Goal
When a contract self-destructs and forces ETH to an address, that value flow must appear as a movement (and thus transfer) so L4 can classify it (e.g. SingleAssetInflow for recipient). No reliance on symmetric "sender" transfer events.

## Tasks
- [ ] Audit reconstruction: all trace types that move value (including `selfdestruct` / `suicide`) produce exactly one Movement (from → to, NativeEth, amount).
- [ ] Add integration or engine test: selfdestruct A → B produces one transfer; flow shows B inflow, A outflow; L4 emits appropriate primitives.
- [ ] Document any chain/indexer quirks (e.g. trace shape for selfdestruct) in boundary or README.

## Acceptance
- Force-ETH / selfdestruct flows are represented as transfers and appear in FlowState and primitives.
- No "asset appears with no sender transfer" gap for NativeEth when traces are present.

## Labels
`layer-1`, `reconstruction`, `engine`
