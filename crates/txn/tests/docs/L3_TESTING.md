# Paralens — End-to-End Test Suite Documentation
## Layers: L1 Evidence → L2 TVFG → L3 Scope Tree → L3 Primitives

> **Purpose:** This document specifies every test that must exist before the engine can be considered correct. Tests are organized by layer, then by transaction category. Each test states the fixture (real or synthetic), what the layer must produce, and the critical invariant being verified. Where a known gap exists in the current engine, it is marked **[GAP]**.

---

## 0. Testing Principles & Invariants

Before individual test cases, the following **cross-layer invariants** must hold for every single transaction processed. These should be asserted as post-conditions after every test, not just the ones where they are the focus.

### Global Invariants (Assert on Every Test)

| # | Invariant | Description |
|---|-----------|-------------|
| G1 | **Conservation** | Sum of all signed deltas across all non-mint, non-burn nodes = 0 for every asset lane. Nothing created or destroyed unless there is an explicit mint or burn edge. |
| G2 | **Coverage** | `structural_coverage_numerator == structural_coverage_denominator`. Every economic movement must be claimed by exactly one primitive. No edge left behind, no edge claimed twice. |
| G3 | **Edge uniqueness** | Every edge ID appears in at most one leaf scope and at most one primitive. |
| G4 | **Primitive actor presence** | Every primitive with `kind != Residual` must have `actor: Some(...)`. |
| G5 | **Ordered edges consistency** | `ordered_edges` in every primitive must be a subset of `edge_ids`, sorted by `execution_index`. |
| G6 | **Delta sign consistency** | For every edge from node A to node B: delta[A] decreases by `amount`, delta[B] increases by `amount`. No exceptions. |
| G7 | **Non-economic events classified** | Every log that is not an ERC-20/ERC-721/ERC-1155 transfer must appear in `non_value_events`. Nothing silently dropped. |
| G8 | **Scope tree coverage** | Every edge in the TVFG appears in exactly one leaf scope's `edge_ids`. |
| G9 | **Mint/burn node usage** | `mint_source` and `burn_sink` nodes only appear as `from`/`to` on edges where `mint == true` or `burn == true` respectively. |
| G10 | **Zero-value movements excluded** | No edge with `amount == 0` may be included in the TVFG as an economic edge. It must appear as a non-value event if logged at all. |

---

## 1. L1 Evidence Layer

The L1 layer is responsible for correctly extracting raw evidence from RPC responses: call traces, logs, and balance diffs. Failures here cascade silently into every layer above.

### 1.1 Log Parsing

#### TEST-L1-LOG-001: Standard ERC-20 Transfer log
- **Fixture:** Any simple USDC transfer transaction
- **Input:** Raw `eth_getLogs` or `trace_transaction` response
- **Must produce:** One log record with topic0 = `0xddf252ad...`, correct `from`, `to`, `value` decoded
- **Critical:** `value` must use token-native decimals (raw uint256), not normalized. Normalization must never happen at L1.

#### TEST-L1-LOG-002: ERC-20 Transfer log with non-standard padding
- **Fixture:** Some older tokens (e.g. early USDT) emit non-padded topics
- **Must produce:** Correctly decoded addresses despite non-standard ABI encoding
- **[GAP]** Verify the engine does not silently drop or misparse these

#### TEST-L1-LOG-003: ERC-721 Transfer log (tokenId in data vs topic)
- **Fixture:** An NFT transfer where `tokenId` is topic3 (indexed)
- **Must produce:** Classified as `Erc721`, not `Erc20`. `amount = 1`. `token_id` field populated.
- **Critical:** Must not confuse the uint256 tokenId with a fungible amount

#### TEST-L1-LOG-004: ERC-1155 TransferSingle log
- **Fixture:** An ERC-1155 single transfer
- **Must produce:** `Erc1155` classification, correct `id` and `value`

#### TEST-L1-LOG-005: ERC-1155 TransferBatch log
- **Fixture:** An ERC-1155 batch transfer (multiple ids and values in one log)
- **Must produce:** N separate movement records, one per (id, value) pair
- **[GAP]** Confirm batch decomposition exists and is tested

#### TEST-L1-LOG-006: Log emitted by a proxy contract
- **Fixture:** USDC (proxy → implementation). The log is emitted by the proxy address but the implementation executes the code
- **Must produce:** `emitter` = proxy address, `execution_caller` = proxy address. Storage host attribution correct.

#### TEST-L1-LOG-007: Duplicate log indices in the same transaction
- **Fixture:** Synthetic — two logs with the same index (pathological RPC response)
- **Must produce:** Error or deduplication, not silent corruption

#### TEST-L1-LOG-008: Log with no matching trace frame
- **Fixture:** Logs that appear to have no corresponding call frame (e.g. emitted from a selfdestruct or unusual execution path)
- **Must produce:** `frame_index: None` in provenance, correctly routed to root scope

### 1.2 Trace Parsing

#### TEST-L1-TRACE-001: Simple call depth 1
- **Fixture:** EOA → contract call
- **Must produce:** One frame at depth 1, correct `from`, `to`, `calldata`, `value`, `output`

#### TEST-L1-TRACE-002: Nested delegatecall chain
- **Fixture:** EOA → Proxy (delegatecall) → Implementation. (USDC is an example)
- **Must produce:** Correct `call_depth`, `storage_host` = proxy (not implementation), `execution_caller` = proxy
- **Critical:** Delegatecall must NOT change who the storage host is. This is the most common source of misattribution.

#### TEST-L1-TRACE-003: Call that reverts mid-execution
- **Fixture:** A transaction that partially executes then reverts a sub-call (try/catch pattern)
- **Must produce:** Reverted sub-frames excluded from evidence. Logs from reverted frames excluded.
- **[GAP]** Verify reverted-frame log exclusion is implemented

#### TEST-L1-TRACE-004: staticcall producing no state changes
- **Fixture:** Any `balanceOf` staticcall in a trace (present in the flash loan tx we analyzed)
- **Must produce:** Zero movement records. Staticcalls are never economic.

#### TEST-L1-TRACE-005: CREATE and CREATE2 calls
- **Fixture:** A factory contract deploying a new contract mid-transaction
- **Must produce:** The deployed contract's address captured. Any token transfers TO the new address have a valid `to` node.

#### TEST-L1-TRACE-006: SELFDESTRUCT with ETH transfer
- **Fixture:** A contract that selfdestructs and sends ETH to a beneficiary
- **Must produce:** ETH movement recorded with `burn = true` on the from side (contract ceases to exist)
- **[GAP]** ETH movements from selfdestruct are a known blind spot in log-based engines

#### TEST-L1-TRACE-007: Call with ETH value > 0 (native ETH transfer)
- **Fixture:** A call with non-zero `value` in the trace
- **Must produce:** Synthetic ETH movement edge, correctly attributed, not dependent on any log

### 1.3 Balance Diffs

#### TEST-L1-BALANCEDIFF-001: Fee-on-transfer token
- **Fixture:** SAFEMOON, or any token that takes a fee on transfer
- **Input:** `eth_getStorageAt` balance diffs showing received amount < sent amount
- **Must produce:** Two separate amounts: `amount_sent` and `amount_received`, with the delta flagged
- **[GAP]** Verify `BalanceDiffMissingForFotOrRebasing` refusal fires correctly if diffs unavailable

#### TEST-L1-BALANCEDIFF-002: Rebasing token (stETH)
- **Fixture:** stETH transfer where balance changes asynchronously
- **Must produce:** Flagged as rebasing, movement amount sourced from balance diff not log value

---

## 2. L2 Ledger / TVFG Layer

The L2 layer builds the Token Value Flow Graph from L1 evidence. Tests here verify node/edge construction, delta accounting, and flow statistics.

### 2.1 Node Construction

#### TEST-L2-NODE-001: Deduplication of addresses across edges
- **Fixture:** Any transaction where the same address appears in multiple transfers
- **Must produce:** Single node per address. `by_address` map has no duplicates.

#### TEST-L2-NODE-002: Mint source and burn sink are never real addresses
- **Must produce:** `mint_source` node has address `0x000...001`, `burn_sink` has `0x000...002` (or your sentinel). These addresses must never appear in the real token transfer addresses.

#### TEST-L2-NODE-003: Node delta matches sum of edges
- **For every node:** `delta[asset] == sum(inbound edges for asset) - sum(outbound edges for asset)`
- This is G1 restated at the node level. Must be verified per-node, not just globally.

### 2.2 Edge Construction

#### TEST-L2-EDGE-001: Log-sourced edge provenance completeness
- **Must produce:** Every log-sourced edge has `log_index: Some(...)`, `frame_index: Some(...)`, `emitter: Some(...)`

#### TEST-L2-EDGE-002: Trace-sourced edge (native ETH) provenance
- **Must produce:** `source: Trace`, `log_index: None`, `trace_address` populated

#### TEST-L2-EDGE-003: Execution ordering is globally monotone
- **Must produce:** `execution_index` values across all edges reflect actual on-chain execution order. No two edges share the same `execution_index`.

#### TEST-L2-EDGE-004: Flash loan borrow and repay are separate edges, not cancelled
- **Fixture:** The Balancer flash loan tx `0x7d1583...`
- **Must produce:** TWO edges for USDC — one out (borrow) and one in (repay) — both present in the TVFG. They must NOT be netted to zero and eliminated.
- **Critical:** Netting the flash loan would make the transaction look like a free WETH gain. This is the most dangerous accounting error for this pattern.

#### TEST-L2-EDGE-005: WETH deposit creates synthetic edge
- **Fixture:** Any WETH wrap transaction (call `deposit()` with ETH)
- **Must produce:** One ETH outbound edge from user (trace-sourced), one WETH inbound edge (log-sourced). ETH side must be `burn = false` if ETH goes to WETH contract, or `burn = true` only if contract holds it as reserve.

#### TEST-L2-EDGE-006: WETH withdrawal creates synthetic edge
- Same as above but in reverse. ETH received by user, WETH burned.

#### TEST-L2-EDGE-007: flow_stats.counterparties is populated
- **For every node:** `flow_stats[asset].counterparties` must contain the node IDs of all direct counterparties for that asset. Used for attribution. Verify it is never empty when edges exist.

### 2.3 Asset (Lane) Identity

#### TEST-L2-LANE-001: Same token, different amounts — same lane ID
- The lane ID must be derived from the token contract address, not the amount. Two USDC transfers of different sizes must share a lane.

#### TEST-L2-LANE-002: Two different tokens with similar addresses do not share a lane
- Sanity check that lane ID derivation is collision-resistant.

#### TEST-L2-LANE-003: ERC-1155 lane includes token ID
- **Must produce:** Lane for ERC-1155 is `(contract_address, token_id)`, not just `contract_address`. Two different token IDs from the same contract are different lanes.
- **[GAP]** Verify ERC-1155 lane ID construction is correct

---

## 3. L3 Scope Tree Layer

The scope tree determines which edges are analyzed together. Incorrect scope segmentation is the root cause of the primitive misclassification we already found (flash loan → 3x LinearFlow).

### 3.1 Scope Tree Structure

#### TEST-L3-SCOPE-001: Root scope always present
- **Must produce:** Scope 0 with `kind: WholeTransaction`, `parent: None`

#### TEST-L3-SCOPE-002: Every edge appears in exactly one leaf scope
- This is G8. Verified by checking `edge_to_leaf` covers all edge IDs with no repeats.

#### TEST-L3-SCOPE-003: Leaf scope children list is empty
- Scopes with `children: []` must match the set of scopes in `edge_to_leaf` values.

#### TEST-L3-SCOPE-004: Frame-level scope groups all edges from the same frame
- **Fixture:** A Uniswap V2 swap (2 ERC-20 transfers emitted from the same frame)
- **Must produce:** Both edges in the same frame scope, not split across scopes

#### TEST-L3-SCOPE-005: Cross-frame edges do NOT get merged at frame level
- **Fixture:** The Balancer flash loan (borrow at frame 5, repay at frame 10)
- **Must produce:** Two separate frame scopes — this is correct behavior at L3 scope level
- **Critical:** The merging of these into a round-trip must happen at a higher level (composition), NOT by incorrectly merging frame scopes

#### TEST-L3-SCOPE-006: actor_candidates never empty for scope with edges
- **Must produce:** Every scope with `edge_ids.len() > 0` has at least one `actor_candidate`
- **[GAP]** What happens when both `from` and `to` of an edge are the mint/burn sentinels?

#### TEST-L3-SCOPE-007: OrderedComponent scope only created when component has ≥2 edges
- **Must produce:** No single-edge `OrderedComponent` scopes. Single edges become `FrameSubtree` leaves directly.

#### TEST-L3-SCOPE-008: Non-contiguous component is not collapsed into OrderedComponent
- **Fixture:** Synthetic — a frame where edges 0, 2, 4 are connected but edge 1 and 3 are unrelated and interleaved
- **Must produce:** Component NOT classified as `OrderedComponent`, scope marked `Candidate`

### 3.2 Scope Tree — Flash Loan Specific

#### TEST-L3-SCOPE-009: Flash loan borrow/repay in separate leaf scopes
- **Fixture:** `0x7d1583...` (Balancer flash loan)
- **Must produce:** Edge 0 (borrow) and Edge 2 (repay) in separate leaf scopes. This is the known behavior.
- **Assert:** Root scope `edge_ids` is empty (all edges claimed by leaves)
- **Note:** This test documents the current behavior as EXPECTED. The round-trip detection is a composition concern, not a scope concern.

---

## 4. L3 Primitives Layer

This is where most classification bugs will surface. Every primitive kind needs positive tests, negative tests (should NOT fire), and boundary tests.

### 4.1 LinearFlow

#### TEST-L3-PRIM-001: Simple ERC-20 transfer → LinearFlow
- **Fixture:** Wallet A sends 100 USDC to wallet B, nothing else
- **Must produce:** 1 primitive, `kind: LinearFlow`, 2 participant nodes, 1 lane, actor = A or B (A preferred as sender)

#### TEST-L3-PRIM-002: Single-edge scope → always LinearFlow, never ExchangeLeg
- **Must produce:** Any scope with exactly 1 edge produces `LinearFlow`. Even if semantically it "looks like" part of a swap. Single-edge scopes cannot be ExchangeLegs.

#### TEST-L3-PRIM-003: LinearFlow actor selection — sender preferred
- **Must produce:** `actor` is the sending node (the one with negative delta), not the receiving node

#### TEST-L3-PRIM-004: LinearFlow with fee-on-transfer
- **Fixture:** A FOT token transfer where received < sent
- **Must produce:** Two edges (one for amount_sent, one for amount_received) in the TVFG. At L3, these may form a LinearFlow + a small burn, or the FOT delta is absorbed as a burn edge
- **[GAP]** Verify how FOT is modeled — two edges or one with a burn?

### 4.2 ExchangeLeg

#### TEST-L3-PRIM-005: Uniswap V2 swap → ExchangeLeg
- **Fixture:** A direct Uniswap V2 swap (e.g. ETH → USDC), where both token transfers happen in the same call frame
- **Must produce:** 1 primitive, `kind: ExchangeLeg`, 2 lanes, `EdgeClosed` invariant, `LaneClosed` invariant
- **Critical:** Both edges must be in the same scope for this to fire

#### TEST-L3-PRIM-006: ExchangeLeg requires exactly 2 lanes
- **Must produce:** A scope with 3 lanes cannot produce `ExchangeLeg`, it must produce `MultiHopRoute` or `Residual`

#### TEST-L3-PRIM-007: ExchangeLeg with non-equal in/out amounts (price impact, slippage)
- **Fixture:** A large swap with significant price impact
- **Must produce:** `ExchangeLeg` still fires. The amounts being unequal is normal and must not trigger a refusal.

#### TEST-L3-PRIM-008: ExchangeLeg does NOT fire when edge_closed fails
- **Fixture:** Synthetic — a scope with 2 lanes and 2 edges, but one participant has other edges outside this scope on the same lane
- **Must produce:** `edge_closed` returns false → does NOT produce `ExchangeLeg`

#### TEST-L3-PRIM-009: Curve stable swap (same-asset pool conceptually, but different token addresses)
- **Fixture:** USDC → USDT on Curve
- **Must produce:** `ExchangeLeg` with 2 distinct lanes (USDC ≠ USDT)

### 4.3 MultiHopRoute

#### TEST-L3-PRIM-010: Uniswap V3 multi-hop swap (USDC → WETH → ARB in one tx)
- **Fixture:** A 2-hop Uniswap V3 swap executed via the router in a single frame
- **Must produce:** 1 primitive, `kind: MultiHopRoute`, 3 lanes (USDC, WETH, ARB), intermediate WETH balance = 0 (neutrality invariant), actor = router or user
- **[GAP]** Verify `IntermediateLaneNeutrality` invariant check is implemented

#### TEST-L3-PRIM-011: 3-hop route (USDC → WETH → WBTC → DAI)
- **Must produce:** `MultiHopRoute` with 4 lanes, 3 intermediate nodes all neutral

#### TEST-L3-PRIM-012: MultiHopRoute — intermediate node neutrality violation
- **Fixture:** Synthetic — a 3-edge path where the middle node keeps some token (protocol fee)
- **Must produce:** `IntermediateLaneNeutrality` fails → `Residual` or reclassification

#### TEST-L3-PRIM-013: 1inch aggregator multi-route (same user, multiple paths to same destination)
- **Fixture:** 1inch split route — user sends 1000 USDC, it flows through 2 parallel paths and recombines
- **Must produce:** Possibly two `ExchangeLeg` or one `MultiHopRoute` with fork structure
- **[GAP]** Parallel/forked flows are not covered by any current primitive kind. This may need a new `SplitRoute` primitive or the scoping needs to handle parallel execution.

### 4.4 ClosedCycle

#### TEST-L3-PRIM-014: Simple 2-party same-asset cycle (A sends USDC to B, B sends USDC back to A, same amounts)
- **Fixture:** Synthetic
- **Must produce:** `kind: ClosedCycle`, both nodes net-zero, no profit beneficiary

#### TEST-L3-PRIM-015: ClosedCycle with tiny residual (rounding)
- **Fixture:** A cycle where amounts differ by 1 wei
- **Must produce:** Still `ClosedCycle`, not `ProfitableClosedCycle` — the 1 wei difference should not trigger profit detection
- **[GAP]** What is the threshold for "profitable"? Document and test.

### 4.5 ProfitableClosedCycle

#### TEST-L3-PRIM-016: Simple 3-party arbitrage (USDC → WETH → USDC, profit in USDC)
- **Fixture:** A classic 3-pool arb: buy WETH cheap on Uniswap, sell WETH expensive on Curve, net positive USDC
- **Must produce:** `kind: ProfitableClosedCycle`, `UniqueProfitBeneficiary` invariant, `SameLaneProfit` invariant. The profit beneficiary is the arb bot address.

#### TEST-L3-PRIM-017: Arb with 4 hops across 4 DEXes
- **Must produce:** `ProfitableClosedCycle` regardless of hop count

#### TEST-L3-PRIM-018: ProfitableClosedCycle — two addresses both show positive delta
- **Fixture:** Synthetic — a cycle where both node A and node B gain tokens
- **Must produce:** `UniqueProfitBeneficiary` fails → does NOT produce `ProfitableClosedCycle`

#### TEST-L3-PRIM-019: ProfitableClosedCycle — profit beneficiary has residual in a SECOND lane
- **Fixture:** Synthetic — profit beneficiary gains 100 USDC AND loses 0.001 WETH (gas refund edge)
- **Must produce:** `SameLaneProfit` fails (winner has multi-lane non-zero delta) → `ClosedCycle`, not `ProfitableClosedCycle`

### 4.6 RoundTripEnvelope

#### TEST-L3-PRIM-020: Balancer flash loan (the `0x7d1583...` transaction) — **THE KNOWN GAP**
- **Fixture:** `0x7d1583756920f2c8d027a7c6794f81cc4baf65adf64b4869ed578c0020787be1`
- **Current output:** 3x `LinearFlow` — WRONG at the semantic level
- **Expected output:** 1x `RoundTripEnvelope` (USDC borrow + USDC repay) + 1x `LinearFlow` (WETH profit extraction)
- **This test must FAIL until the composition layer is built.**
- **What needs to pass:** borrow edge (4→3) and repay edge (3→4) same asset, same amount, repay ≥ borrow → `RoundTripEnvelope`

#### TEST-L3-PRIM-021: Aave V3 flash loan with fee
- **Fixture:** A real Aave flash loan transaction
- **Must produce:** `RoundTripEnvelope` where `repay.amount > borrow.amount` (fee included)
- **Critical:** The fee delta should be attributed correctly — it goes to the Aave protocol, not to zero

#### TEST-L3-PRIM-022: Uniswap V3 flash (different from flash loan — it's a `flash()` call)
- **Fixture:** A Uniswap V3 `flash()` call
- **Must produce:** `RoundTripEnvelope`

#### TEST-L3-PRIM-023: Nested flash loan (flash loan inside a flash loan)
- **Fixture:** An Aave flash loan that internally takes a Balancer flash loan
- **Must produce:** Two `RoundTripEnvelope` primitives, correctly scoped — the inner one does not consume edges that belong to the outer one
- **[GAP]** Highly likely to break scope tree. Critical to test.

#### TEST-L3-PRIM-024: Flash loan with zero repayment (Balancer 0% fee, exact amount)
- **Fixture:** `0x7d1583...` again — `feeAmount = 0`, `repay == borrow` exactly
- **Must produce:** `RoundTripEnvelope` — the equality case (`repay.amount >= borrow.amount` with `==`) must work

#### TEST-L3-PRIM-025: Flash loan where repayment is less than borrow — EXPLOIT / REVERT
- **Fixture:** Synthetic — a transaction that tries to repay less (should revert on-chain)
- **Must produce:** Since reverted transactions still reach L3 in some engines — verify the engine handles the revert correctly. If the tx succeeded, it should be a `Residual` with `EdgeClosureFailed`.

### 4.7 Residual

#### TEST-L3-PRIM-026: Unknown contract interaction with opaque token movement
- **Fixture:** A transaction interacting with an unlabeled contract that transfers tokens in an unusual pattern
- **Must produce:** `kind: Residual`, `ResidualReason::UnknownButTraced`, `refusal_reasons` populated

#### TEST-L3-PRIM-027: Residual with InsufficientCausalOrdering
- **Fixture:** A transaction where two edges in the same scope have the same `execution_index`
- **Must produce:** `RefusalReason::InsufficientCausalOrdering`

#### TEST-L3-PRIM-028: Residual does not violate conservation (G1)
- **Even for Residual primitives:** The delta accounting must still sum to zero. Residual means "we don't know the semantic pattern" not "the math is wrong."

### 4.8 Missing Primitive Kinds (Current Gaps — Need Design Before Tests)

These transaction patterns exist in the real world but have no matching primitive kind yet. Each represents a classification gap that will produce `Residual` today.

#### TEST-L3-PRIM-GAP-001: Liquidity Provision (AddLiquidity)
- **Pattern:** User sends Token A + Token B to a pool, receives LP tokens
- **Needed primitive:** `LiquidityProvision` with `ExchangeLeg`-like structure but 2-in-1-out
- **Current behavior:** Will produce `Residual` because 3 lanes don't match `ExchangeLeg` (2 lanes) and it's not a cycle
- **[GAP]**

#### TEST-L3-PRIM-GAP-002: Liquidity Removal (RemoveLiquidity)
- **Pattern:** User burns LP tokens, receives Token A + Token B
- **Needed primitive:** Inverse of AddLiquidity
- **[GAP]**

#### TEST-L3-PRIM-GAP-003: Staking / Liquid Staking (ETH → stETH)
- **Pattern:** User sends ETH to Lido, receives stETH mint
- **Is this an ExchangeLeg or a Mint?** stETH is minted (no prior holder), so the edge comes from `mint_source`. Current `ExchangeLeg` check has `!has_mint_or_burn`. This will fail.
- **[GAP]** Minted-output swaps need special handling.

#### TEST-L3-PRIM-GAP-004: Lending — Deposit (supply collateral)
- **Pattern:** User sends USDC to Aave, receives aUSDC
- **Same as staking in structure.** aUSDC is minted.
- **[GAP]**

#### TEST-L3-PRIM-GAP-005: Lending — Borrow
- **Pattern:** User receives USDC from Aave pool (minted debt token + actual USDC out)
- **[GAP]**

#### TEST-L3-PRIM-GAP-006: Lending — Liquidation
- **Pattern:** Liquidator sends repayment token, receives collateral at a discount. Flash loan often wraps it.
- **Needed:** `Liquidation` primitive. Currently produces a complex `Residual`.
- **[GAP]**

#### TEST-L3-PRIM-GAP-007: NFT Sale (ETH → NFT)
- **Pattern:** Buyer sends ETH, receives ERC-721. This is a 2-lane ExchangeLeg but one lane is non-fungible.
- **Current behavior:** `ExchangeLeg` check may fire if `asset_kind` is not gated. Or it may break because `amount = 1` for an NFT.
- **[GAP]** Verify `ExchangeLeg` correctly handles ERC-721 lanes

#### TEST-L3-PRIM-GAP-008: NFT Royalty Split
- **Pattern:** NFT sale where ETH is split between buyer, seller, and creator (3-way split of one inflow)
- **[GAP]**

#### TEST-L3-PRIM-GAP-009: ERC-4337 Account Abstraction (UserOperation)
- **Pattern:** Bundler submits a UserOperation. The `tx_signer` is the bundler, not the actual account owner. `gas_payer` is the paymaster or the smart account.
- **Current `attribution.authority_status`:** Will show `TxSignerOnly` — WRONG. The actual authority is the smart account owner.
- **[GAP]** Full EAA attribution not yet supported.

#### TEST-L3-PRIM-GAP-010: Permit2 + Action in same transaction
- **Pattern:** User signs a Permit2 off-chain approval, then the transaction uses that permit AND executes a swap in a single tx. The "from" of the token movement is via Permit2, not a direct approval.
- **[GAP]** Verify origin uncertainty does not fire incorrectly for Permit2 flows

#### TEST-L3-PRIM-GAP-011: Sandwich Attack (3 transactions, not 1)
- **Note:** A sandwich attack spans 3 separate transactions. This cannot be detected within a single transaction. This gap is by design at the single-tx level, but document it explicitly so the composition layer (multi-tx analysis) can address it.

#### TEST-L3-PRIM-GAP-012: JIT Liquidity (add + remove in same block, different txs)
- **Same as above — multi-tx pattern.**

---

## 5. Attribution Layer Tests

The `AttributionContext` determines who is responsible for a transaction. Wrong attribution leads to wrong actor assignment in primitives.

#### TEST-L3-ATTR-001: Simple EOA → contract call
- **Must produce:** `tx_signer == authority_subject`, `authority_status: TxSignerOnly`

#### TEST-L3-ATTR-002: Contract wallet (Gnosis Safe multisig) executing a call
- **Fixture:** A Gnosis Safe `execTransaction` call
- **Must produce:** `authority_subject` = Safe address (not the raw tx signer), `authority_status: SmartAccount`
- **[GAP]** `SmartAccountOwnerUnverified` refusal will fire unless Safe is in a registry

#### TEST-L3-ATTR-003: MEV bot — flash loan initiator is the beneficiary
- **Fixture:** `0x7d1583...`
- **Must produce:** `tx_signer = 0x269ff4d0...`, `beneficiary_candidates` contains `0x269ff4d0...` (receives WETH profit)
- **Critical:** The initiator and beneficiary are the same address — this is the defining pattern of self-directed MEV

#### TEST-L3-ATTR-004: MEV bot via a relay / private mempool
- **Fixture:** A transaction where `tx_signer` pays gas but a different contract is the actual operator
- **[GAP]**

---

## 6. Edge Cases and Adversarial Inputs

These tests are specifically designed to break the engine. All should produce either a correct result or a gracefully refused `Residual`, never a panic, silent corruption, or assertion failure.

#### TEST-EDGE-001: Transaction with 0 token transfers
- **Fixture:** A pure ETH transfer, or a contract call that changes no token balances
- **Must produce:** `economic_movements = 0`, empty TVFG (only sentinel nodes), empty primitives

#### TEST-EDGE-002: Transaction with 1000+ log events (high-volume batch)
- **Fixture:** A large batch transfer or airdrop contract
- **Must produce:** All movements accounted for. No OOM or timeout.

#### TEST-EDGE-003: Same token transferred in a tight loop (e.g. 50 hops through 50 contracts)
- **Must produce:** Correctly scoped. Should likely produce a `MultiHopRoute` or chain of `LinearFlow`s. Must not stack-overflow.

#### TEST-EDGE-004: Token with address `0x000...000` (zero address mint/burn)
- **Must produce:** Correctly identified as mint (transfer FROM zero) or burn (transfer TO zero)

#### TEST-EDGE-005: Transfer to self (A → A)
- **Fixture:** A contract that transfers tokens to itself (common in some DeFi patterns for accounting resets)
- **Must produce:** Delta[A] = 0. Edge still recorded. Not silently dropped.

#### TEST-EDGE-006: Overflow-safe amounts
- **Fixture:** A token with 36 decimal places, large amount close to uint256 max
- **Must produce:** No integer overflow anywhere in delta computation. Rust's `I256` must handle this.

#### TEST-EDGE-007: Transaction that was reverted
- **Fixture:** A failed (status = 0) transaction
- **Must produce:** All layers return empty/zero results, no partial state. A failed transaction moves nothing.

#### TEST-EDGE-008: Transaction with conflicting balance diffs and log events
- **Fixture:** A token that emits incorrect Transfer logs (amount doesn't match actual balance change)
- **Must produce:** `RefusalReason::BalanceDiffConflict` or `ConflictingEvidence`. Must not silently trust the wrong source.
- **[GAP]** Verify conflict detection is implemented

#### TEST-EDGE-009: Origin uncertainty — transfer triggered by an off-chain signed message
- **Fixture:** A transfer via `transferWithAuthorization` (EIP-3009) where the actual authorizer is not the tx sender
- **Must produce:** `origin_uncertain: true` on the relevant edge, `RefusalReason::OriginUncertain` if the primitive requires origin certainty

#### TEST-EDGE-010: Two tokens at the same address (proxy upgrade mid-history)
- **Note:** This is a real-world scenario for historical analysis. Document that the engine assumes one token per address at a given block, and that cross-block analysis is out of scope.

---

## 7. Regression Tests (Real Transaction Corpus)

These are specific real transactions that must pass as the canonical regression set. Each is chosen because it exercises a specific code path.

| Test ID | Transaction Hash | Chain | Primary Pattern | Why Critical |
|---------|-----------------|-------|-----------------|--------------|
| REG-001 | `0x7d1583756920f2c8d027a7c6794f81cc4baf65adf64b4869ed578c0020787be1` | Ethereum | Flash loan + swap | The known gap. 3x LinearFlow today, must become RoundTripEnvelope after composition layer |
| REG-002 | *(Uniswap V2 swap)* | Ethereum | ExchangeLeg | Simplest 2-token swap, golden path |
| REG-003 | *(Uniswap V3 multi-hop)* | Ethereum | MultiHopRoute | 3-lane route with intermediate neutrality |
| REG-004 | *(Pure ETH transfer)* | Ethereum | LinearFlow (ETH) | Trace-sourced edge with no logs |
| REG-005 | *(Aave V3 flash loan with fee)* | Ethereum | RoundTripEnvelope | Flash loan with non-zero fee — repay > borrow |
| REG-006 | *(Gnosis Safe multisig tx)* | Ethereum | Attribution | tx_signer ≠ authority_subject |
| REG-007 | *(USDC Permit2 + swap)* | Ethereum | ExchangeLeg + attribution | Off-chain permit, verify origin_uncertain handling |
| REG-008 | *(NFT sale on OpenSea)* | Ethereum | ExchangeLeg (ERC-721) | Non-fungible lane in an exchange |
| REG-009 | *(Lido ETH → stETH)* | Ethereum | Mint + LinearFlow | Mint-output swap gap |
| REG-010 | *(Complex MEV — 4-pool arb)* | Ethereum | ProfitableClosedCycle | Profit beneficiary correctly identified |

---

## 8. Test Infrastructure Requirements

These are not individual tests but requirements for the test harness itself.

### 8.1 Fixture Management
- All real transaction fixtures must be stored as **deterministic snapshots** of RPC responses (`eth_getTransactionReceipt`, `debug_traceTransaction`, `eth_getLogs`). Never make live RPC calls in tests.
- Fixture files must be versioned. Any change to a fixture must be a deliberate, reviewed decision.
- Synthetic fixtures must be clearly labeled as such and must include a comment explaining what property they are designed to exercise.

### 8.2 Assertion Helpers
- A `assert_tvfg_valid(tvfg)` helper that checks G1–G10 globally
- A `assert_primitive_covers_all_edges(primitives, tvfg)` helper for G2
- A `assert_no_double_claim(primitives)` helper for G3
- A `assert_layer_deterministic(tx_hash)` helper that runs the engine twice on the same input and diffs the output — must be identical

### 8.3 Test Categories as Cargo Features
```
cargo test --test l1  # L1 evidence tests only
cargo test --test l2  # L2 TVFG tests only  
cargo test --test l3  # L3 scope + primitives tests
cargo test --test regression  # Real transaction regression suite
cargo test --test adversarial  # Edge case / adversarial tests
```

### 8.4 Coverage Tracking
- Track which `StructuralPrimitiveKind` variants have at least one positive test and one negative test
- Track which `RefusalReason` variants have at least one test that causes them to fire
- Any `RefusalReason` variant with zero tests is a dead code risk

---

## 9. Summary of Critical Gaps

| Priority | Gap | Description | Affected Tests |
|----------|-----|-------------|---------------|
| **P0** | Flash loan / RoundTripEnvelope detection | Borrow and repay in different frames never compose | REG-001, TEST-L3-PRIM-020..025 |
| **P0** | Conservation invariant (G1) is not asserted | No test verifies delta sum = 0 globally | G1, TEST-L2-NODE-003 |
| **P0** | Reverted sub-call log exclusion | Logs from reverted frames may be included | TEST-L1-TRACE-003 |
| **P1** | ERC-1155 batch decomposition | TransferBatch not confirmed to decompose correctly | TEST-L1-LOG-005 |
| **P1** | Fee-on-transfer token handling | FOT delta not confirmed to produce correct edge structure | TEST-L1-BALANCEDIFF-001, TEST-L3-PRIM-004 |
| **P1** | Mint-output pattern (staking, lending supply) | `!has_mint_or_burn` gates out all minted-output exchanges | TEST-L3-PRIM-GAP-003..005 |
| **P1** | Parallel/split route flows | No primitive kind for forked flows | TEST-L3-PRIM-013, TEST-L3-PRIM-GAP-001 |
| **P2** | ERC-4337 account abstraction attribution | `tx_signer` ≠ account owner in AA txs | TEST-L3-ATTR-002, TEST-L3-PRIM-GAP-009 |
| **P2** | NFT (ERC-721) in ExchangeLeg | Unclear if `ExchangeLeg` handles non-fungible lanes correctly | TEST-L3-PRIM-GAP-007 |
| **P2** | Nested flash loans | Inner flash loan may corrupt outer scope tree | TEST-L3-PRIM-023 |
| **P3** | Conflicting evidence (log vs balance diff) | No verified conflict detection path | TEST-EDGE-008 |
| **P3** | `RefusalReason` coverage tracking | No tooling to detect dead refusal reasons | §8.4 |

## Gaps you already marked (non‑balance‑diff)

| Test ID | Gap | Priority |
|---------|-----|----------|
| TEST-L1-LOG-005 | ERC-1155 `TransferBatch` decomposition not tested / implemented | **P1** |
| TEST-L1-TRACE-003 | Reverted sub‑call log exclusion not verified | **P0** (flash loan-like) |
| TEST-L3-PRIM-020 | Flash loan → `RoundTripEnvelope` missing (the known gap) | **P0** |
| TEST-L3-PRIM-013 | Parallel / split routes have no primitive | **P1** |
| TEST-L3-PRIM-GAP-003..005 | Mint‑output patterns (staking, lending deposit) – gated by `!has_mint_or_burn` | **P1** |
| TEST-L3-PRIM-GAP-007 | NFT sale – unclear if `ExchangeLeg` handles ERC‑721 lane | **P2** |
| TEST-L3-PRIM-GAP-009 | ERC-4337 attribution (tx_signer ≠ account owner) | **P2** |
| TEST-L3-PRIM-023 | Nested flash loans – scope tree may break | **P2** |
| TEST-EDGE-009 | Origin uncertainty – `transferWithAuthorization` (EIP-3009) not tested | **P2** |
| TEST-L3-PRIM-015 | Threshold for “profit” (1 wei) – not documented / tested | **P2** |
| TEST-L3-SCOPE-006 | Gap: edge with both from/to sentinels – undefined | **P3** |

---

## Additional gaps **not** yet listed in your test suite

### 1. **Multi‑hop route with the same asset at start and end (a loop but not closed because profit in different lane)**
   - Example: USDC → WETH → DAI → USDC **but** the final USDC goes to a different address (not the original sender).  
   - That is not a `ClosedCycle` (because same asset but different participants) and not a `MultiHopRoute` (because final lane equals first lane).  
   - **Missing test:** Should it be `Residual` or a new `RotatingRoute` primitive?  
   - **Recommendation:** Add a test for “same‑asset route with beneficiary change”.

### 2. **Flash loan where the profit is taken in the **same** asset as the loan (e.g., borrow DAI, swap to USDC, swap back to DAI, keep extra DAI)**
   - The `RoundTripEnvelope` primitive only looks at the borrow/repay edges (same asset). The profit (extra DAI) appears as a **delta on the provider**? No, the provider gets back exactly the borrowed amount. The profit goes to the borrower’s own wallet.  
   - The current `detect_round_trip` only checks `repay.amount >= borrow.amount` but does not ensure that the provider’s net on other lanes is zero. The spec (8.4.6) requires: *“The provider’s net delta on all non‑Q lanes touched by the envelope is zero.”*  
   - **Missing test:** A flash loan where the borrower also sends the provider a fee in a **different asset** (e.g., borrow DAI, repay DAI + pay UNI fee). That should **not** be a valid `RoundTripEnvelope` because provider’s net on the fee lane is non‑zero. Your test suite does not cover this negative case.

### 3. **Multi‑hop route with intermediate non‑token transfer (e.g., ETH as intermediate)**
   - ETH native transfers are trace‑sourced, not log‑sourced. The `MultiHopRoute` primitive must handle mixed `MovementSource` (Trace + Log).  
   - **Missing test:** A swap that goes USDC (log) → WETH (log) → ETH (trace) → DAI (log). Ensure `intermediate_lane_neutrality` still works when some edges are from traces.

### 4. **OrderedComponent contiguity test with native ETH transfers (no log indices)**
   - Contiguity check (`component_is_contiguous`) relies on `execution_index`, but native ETH transfers have no `log_index`. The sort key uses `log_index_or_max`, so they are placed correctly. However, the test for non‑contiguous components (TEST-L3-SCOPE-008) uses synthetic edges. There’s no real‑world fixture where a native transfer interleaves with log‑based transfers in the same frame.  
   - **Missing test:** Add a transaction where, inside one call frame, there is a native ETH transfer, then an ERC-20 transfer, then another native ETH transfer – all involving the same participant. Verify `OrderedComponent` is not created because interleaved.

### 5. **Actor election when the scope has multiple participants with equal net**
   - `LinearFlow` picks the sending node (negative delta) as actor.  
   - `ExchangeLeg` picks the actor if unique in the enclosing scope (spec says: “If an actor is unique in the enclosing scope, its delta is -X of A and +Y of B”).  
   - But what if a scope has **two equal‑sized opposite‑net participants** (e.g., a swap where the user and the pool are the only participants, and a third address is a conduit with zero net)? The actor could be either user or pool. The spec (9.5.3) says: “otherwise the motif records the two participant sides without electing an actor.”  
   - **Missing test:** A scope with exactly 2 participants (no third) and an `ExchangeLeg` – the actor should be **the party that is not a pool**? But without registry, you cannot tell. So the motif must have `actor = None`. Your test suite does not have a fixture for a two‑participant exchange without a clear actor (both addresses are unknown contracts). Add TEST-L3-PRIM‑ACTOR‑001.

### 6. **Gas cost attribution for flash loan profit**
   - L6 PnL subtracts gas from the subject. In a flash loan, the subject (beneficiary) is usually the user who received the profit. But gas is paid by the `tx_signer`. If they are different, gas attribution is wrong.  
   - The spec’s `GasAttribution` policy defaults to `ToTxSigner`. For MEV bots where the signer is the same as beneficiary, it’s fine. For a flash loan executed by a contract on behalf of a user, the beneficiary might not pay gas.  
   - **Missing test (L6):** Flash loan where the profit beneficiary is **not** the gas payer. Verify that after‑gas PnL reports gas under `gas_cost_native` but does **not** subtract it from the beneficiary’s profit unless the policy explicitly allows it. (This is an L6 test, not in your current suite because L6 isn’t detailed.)

### 7. **`ResidualReason` variants not tested**
   - Your test suite lists many `ResidualReason` variants (e.g., `GasLikeFee`, `InternalRouterTransit`, `ApprovalAdjacent`, `SideCostUnpriced`, etc.). There are **no tests** that cause these to be emitted (except `UnknownButTraced` via `Residual`).  
   - **Missing tests:** For each `ResidualReason`, create a synthetic fixture that triggers that reason, and assert the reason appears in the output.

### 8. **Lightweight registry for L3 primitives (not balance diff)**
   - You said you’re not adding balance diff in v1, but you *will* need a registry for protocol‑proven motifs (e.g., upgrading `StructuralExchange` to `ProtocolSwap`).  
   - The test suite has **no tests** for registry resolution without balance diffs. For example:  
     - A Uniswap V2 swap with a registry that knows the pool address.  
     - The `ExchangeLeg` should be upgraded to `ProtocolSwap` with `Proven` status.  
   - **Missing tests:** `TEST-L4-REG-001` through `TEST-L4-REG-005` (registry matching, factory‑derived pools, event matching, selector matching, confidence levels).

---

## Summary of critical non‑balance‑diff gaps (your P0/P1)

| Gap | Why critical | Suggested test |
|-----|--------------|----------------|
| Flash loan detection (`RoundTripEnvelope`) | Entire transaction class misclassified | Already REG-001, but needs negative tests |
| Reverted sub‑call log inclusion | Can produce phantom edges | TEST-L1-TRACE-003 – implement now |
| ERC-1155 `TransferBatch` decomposition | Rare but breaks conservation if wrong | TEST-L1-LOG-005 – implement now |
| Mint‑output patterns (staking, lending) | Common DeFi primitives become `Residual` | Create new primitive `MintSwap` or relax `has_mint_or_burn`? |
| Parallel / split routes (1inch) | Very common, no classification | New `SplitRoute` primitive (or keep as `Residual` but document) |
| Actor election with two unknown parties | Motif without actor – not tested | Add synthetic exchange with two EOAs |