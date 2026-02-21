## Goal
Layer 4 must correctly classify fee-on-transfer flows (Exchange + Burn) without overlap. Today L4 schema allows it; L1 may emit a single transfer (sender 100 → receiver 97) and miss the 3 burned.

## Tasks
- [ ] In reconstruction (L1), detect or infer fee-on-transfer behavior when decoding ERC20 Transfer logs (e.g. amount sent ≠ amount received when contract is known fee-on-transfer, or two Transfer events: to receiver + to zero).
- [ ] Emit separate movements/transfers for: (sender → receiver, actual received amount) and (sender → ZERO or contract, fee amount) so L4 can classify Burn + other primitive correctly.
- [ ] Document or add tests for at least one fee-on-transfer token (e.g. USDT on a network where it applies, or a test mock).

## Acceptance
- For a tx that sends fee-on-transfer tokens, we get ≥2 transfers where the burn portion is to ZERO (or equivalent), and L4 emits Burn for that portion and does not overlap with Exchange/SingleAssetOutflow.
- No regression on non-fee tokens.

## Labels
`layer-1`, `reconstruction`, `engine`
