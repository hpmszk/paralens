# CBC Module: Visual & Textual Breakdown

Complete analysis of the Canonical Behavior Class (CBC) classifier in Paralens Layer-1 truth engine: data flow, decision logic, spec compliance, and recommendations.

---

## 1. Full Data Flow Diagram

```mermaid
flowchart LR
    subgraph Raw["Raw HyperSync"]
        TX[Transaction<br/>from, to, value, input, status]
        LOGS[Logs<br/>ERC20 Transfer, WETH Deposit]
        TRACES[Traces<br/>from, to, value, type, trace_address]
    end

    subgraph Compute["compute_derived()"]
        A[assets: HashSet]
        D[deltas: HashMap]
        S[supply_deltas]
        F[Flags: internal_calls,<br/>has_self_destruct, contract_creation,<br/>internal_value_traces, log_count, trace_count]
    end

    subgraph Derived["TxDerived"]
        TD[(assets, deltas, supply_deltas,<br/>internal_calls_present, has_self_destruct,<br/>contract_creation, internal_value_traces,<br/>log_count, trace_count)]
    end

    subgraph Classify["classify()"]
        T0[Tier 0: Failed / Success / NoOp]
        T1[Tier 1: ContractCreation / SelfDestruct]
        T2[Tier 2: PureCall / InternalChain / StateMutation]
        T3[Tier 3: Single-Asset]
        T4[Tier 4: Multi-Asset / BalancedRotation]
        T5[Tier 5: Basket]
        T6[Tier 6: Position]
        T7[Tier 7: Protocol - omitted]
    end

    TX --> Compute
    LOGS --> Compute
    TRACES --> Compute
    Compute --> A
    Compute --> D
    Compute --> S
    Compute --> F
    A --> TD
    D --> TD
    S --> TD
    F --> TD
    TX --> Classify
    TD --> Classify
    Classify --> T0 --> T1 --> T2 --> T3 --> T4 --> T5 --> T6 --> T7
    T7 --> OUT[Vec&lt;CanonicalBehaviorClass&gt;]
```

**Pipeline:** `(tx, logs, traces)` → `compute_derived()` → `TxDerived` → `classify(tx, derived)` → list of CBCs (multiple per tx allowed).

---

## 2. Detailed Decision Tree for `classify()`

Tier order and early exits:

```mermaid
flowchart TD
    START([classify tx, derived])
    FROM[from_key = tx.from]
    IS_SUCCESS{tx.status == Success?}

    START --> FROM --> IS_SUCCESS

    FAIL[Push FAILED_EXECUTION<br/>return]
    IS_SUCCESS -->|no| FAIL

    SUCC[Push SUCCESSFUL_EXECUTION]
    IS_SUCCESS -->|yes| SUCC

    HAS_FLOW{has_any_flow?<br/>any asset: user_delta != 0}
    INPUT_EMPTY{input_empty?<br/>input 0x or 0x00 or empty}
    SUCC --> HAS_FLOW

    NOOP{no_op?<br/>success + input_empty + !has_any_flow<br/>+ log_count==0 + !internal_calls<br/>+ trace_count <= 1}
    HAS_FLOW --> INPUT_EMPTY
    INPUT_EMPTY --> NOOP
    NOOP -->|yes| PNOOP[Push NO_OP_TRANSACTION; return]
    NOOP -->|no| TIER1

    TIER1[Tier 1]
    TIER1 --> CC{contract_creation?}
    CC -->|yes| PCC[Push CONTRACT_CREATION]
    CC --> SD{has_self_destruct?}
    SD -->|yes| PSD[Push SELF_DESTRUCT_EXECUTION]
    SD --> TIER2

    TIER2[Tier 2]
    USER_NO_FLOW{user_has_no_flow?}
    TIER2 --> USER_NO_FLOW
    USER_NO_FLOW -->|!input_empty && user_no_flow| PPCC[Push PURE_CONTRACT_CALL]
    USER_NO_FLOW --> INTERNAL{internal_calls_present?}
    INTERNAL -->|yes| PIEC[Push INTERNAL_EXECUTION_CHAIN]
    INTERNAL --> SMWV{!input_empty && user_no_flow<br/>&& internal_calls?}
    SMWV -->|yes| PSMWV[Push STATE_MUTATION_WITHOUT_VALUE]
    PPCC --> TIER3
    PIEC --> TIER3
    PSMWV --> TIER3
    USER_NO_FLOW --> TIER3

    TIER3[Tier 3 — Single-Asset]
    USER_DELTAS[user_deltas = assets where user delta != 0]
    ASSET_COUNT{asset_count == 1?}
    TIER3 --> USER_DELTAS --> ASSET_COUNT

    ASSET_COUNT -->|no| TIER4
    ASSET_COUNT -->|yes| SINGLE[one asset: user_d and supply_d]

    MINT{supply_d>0 && user_d>0?}
    BURN{supply_d<0 && user_d<0?}
    SINGLE --> MINT
    MINT -->|yes| PMINT[Push SINGLE_ASSET_MINT]
    MINT -->|no| BURN
    BURN -->|yes| PBURN[Push SINGLE_ASSET_BURN]
    BURN -->|no| USER_NEG{user_d < 0?}

    USER_NEG -->|yes| ONLY_LOSES{only user loses<br/>this asset?}
    ONLY_LOSES -->|yes| PLOCK[Push SINGLE_ASSET_LOCK]
    ONLY_LOSES -->|no| PXFER[Push SINGLE_ASSET_TRANSFER]
    USER_NEG -->|no| USER_POS{user_d > 0?}
    USER_POS -->|yes| OTHER_NEG{any other addr<br/>negative for asset?}
    OTHER_NEG -->|yes| PUNLOCK[Push SINGLE_ASSET_UNLOCK]
    OTHER_NEG -->|no| PRECV[Push SINGLE_ASSET_RECEIVE]
    PMINT --> TIER4
    PBURN --> TIER4
    PLOCK --> TIER4
    PXFER --> TIER4
    PUNLOCK --> TIER4
    PRECV --> TIER4

    TIER4[Tier 4]
    TIER4 --> ATOMIC{asset_count==2<br/>&& da<0 && db>0?}
    ATOMIC -->|yes| PAMAE[Push ATOMIC_MULTI_ASSET_EXCHANGE]
    ATOMIC --> MULTI{asset_count>=2,<br/>in_assets ∩ out_assets empty?}
    MULTI -->|yes| PMAE[Push MULTI_ASSET_EXCHANGE]
    MULTI -->|no| BAL{user_net_zero_all &&<br/>internal_calls && !assets.empty<br/>&& internal_value_traces?}
    BAL -->|yes| PBAR[Push BALANCED_ASSET_ROTATION]
    BAL -->|no| TIER5
    PAMAE --> TIER5
    PMAE --> TIER5
    PBAR --> TIER5

    TIER5[Tier 5 — Basket]
    BASKET[Compute assets_out, assets_in, receipt_in, receipt_out]
    TIER5 --> BASKET
    BASKET --> BDEP{assets_out.len()>=1<br/>&& receipt_in present<br/>&& receipt_in ∉ assets_out?}
    BDEP -->|yes| PBDEP[Push ASSET_BASKET_DEPOSIT]
    BDEP -->|no| TIER6
    BASKET --> BWITH{receipt_out present<br/>&& assets_in.len()>=1?}
    BWITH -->|yes| PBWITH[Push ASSET_BASKET_WITHDRAWAL]
    BWITH -->|no| TIER6
    BASKET --> REBAL{assets_out>=1 && assets_in>=1<br/>&& any asset with user_delta==0?}
    REBAL -->|yes| PREBAL[Push ASSET_BASKET_REBALANCE]
    REBAL -->|no| TIER6
    PBDEP --> TIER6
    PBWITH --> TIER6
    PREBAL --> TIER6

    TIER6[Tier 6 — Position]
    TIER6 --> POSOPEN{has ASSET_BASKET_DEPOSIT<br/>&& receipt_in && supply_delta(r)>0?}
    POSOPEN -->|yes| PPOSOPEN[Push POSITION_OPEN]
    POSOPEN -->|else receipt_in| POSINC[Push POSITION_INCREASE]
    TIER6 --> POSDEC{has ASSET_BASKET_WITHDRAWAL<br/>&& receipt_out && supply_delta(r)<0?}
    POSDEC -->|yes| PPOSDEC[Push POSITION_DECREASE]
    POSCLOSE[POSITION_CLOSE removed — needs prior supply]
    PPOSOPEN --> OUT
    POSINC --> OUT
    PPOSDEC --> OUT
    TIER6 --> OUT

    OUT([return out])
    PNOOP --> OUT
    FAIL --> OUT
    PCC --> TIER2
    PSD --> TIER2
```

**Precedence / early exits:**

| Order | Check | Effect |
|-------|--------|--------|
| 1 | `status == Failure` | Only `FailedExecution`, return |
| 2 | `status == Success` | Push `SuccessfulExecution` |
| 3 | NoOp (success + empty input + no flow + no logs + no internal + trace_count≤1) | Push `NoOpTransaction`, return |
| 4 | Tier 1–7 | No further early returns; all matching CBCs accumulated |

**Note:** Tier 3 single-asset uses **user_deltas** (assets with non-zero user delta), not `|A(Tx)|`. So “single asset” in code = “exactly one asset with non-zero user delta,” which can differ from spec’s `|A(Tx)| = 1`.

---

## 3. All 27 CBCs: Conditions, Spec, Examples, Bugs, Improvements

### Tier 0 — Execution Reality

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **FailedExecution** | `tx.status == Some(Failure)` → only this, return | ✅ Yes | Any reverted tx | None | — |
| **SuccessfulExecution** | `tx.status == Some(Success)` → push | ✅ Yes | Any successful tx | None | — |
| **NoOpTransaction** | `is_success && input_empty && !has_any_flow && log_count==0 && !internal_calls_present && trace_count<=1` | ⚠️ Partial | Simple ETH send with value: code treats as “has flow” so no NoOp. Empty-calldata send with value also has flow. Spec: “no storage writes” — not checked. | (1) Spec says “no storage writes”; we don’t have storage. (2) `input_empty` allows `0x` but also single byte `0`; spec “Tx.input == empty” is aligned. (3) trace_count≤1 is stricter than “no traces except top-level CALL” (we don’t inspect type). | Document that storage writes are unobservable at L1; optionally treat “value==0 && input empty && no logs && no internal” as best-effort NoOp. |

### Tier 1 — Contract Lifecycle

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **ContractCreation** | `derived.contract_creation` (`tx.to.is_none()` or trace type create/create2) | ✅ Yes | Deploy contract | None | — |
| **SelfDestructExecution** | `derived.has_self_destruct` (trace type suicide/selfdestruct) | ✅ Yes | Contract selfdestructs | None | — |

### Tier 2 — Control & Execution (Asset-Free)

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **PureContractCall** | `!input_empty && user_has_no_flow` | ✅ Yes | Approval, view call that reverts, etc. | None | — |
| **InternalExecutionChain** | `derived.internal_calls_present` (any trace_address non-empty) | ✅ Yes | Any tx with internal calls | None | — |
| **StateMutationWithoutValue** | `!input_empty && user_has_no_flow && internal_calls_present` | ⚠️ Partial | Approval, governance vote | Spec: “∃ storage write”; we approximate by “has calldata + no asset flow + internal calls.” No actual SLOAD/SSTORE. | Document as best-effort; if trace/state-diff ever available, gate on actual storage writes. |

### Tier 3 — Single-Asset Value Movement

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **SingleAssetTransfer** | Exactly one asset with non-zero user delta; `user_d < 0`; not “only user loses”; so at least one other address also has negative delta for that asset | ✅ Yes | User and another both send same token to a third | Spec says “∃ v : Δ(v,a)>0”; we require another loser. Algebraically equivalent for one asset. | — |
| **SingleAssetReceive** | Exactly one asset with non-zero user delta; `user_d > 0`; no other address with negative delta for that asset | ⚠️ Spec divergence | User receives airdrop (one token only) | **Spec:** `\|A(Tx)\| = 1` (whole tx touches one asset). **Code:** `user_deltas.len() == 1` (user touches one asset). So: tx with ETH + token where user only receives token → we classify SingleAssetReceive; spec would not (\|A(Tx)\|=2). **Over-triggering:** Any “user only gains one asset” is SingleAssetReceive even when tx touches more assets. | Use `derived.assets.len() == 1` for Tier 3 single-asset branch so that \|A(Tx)\| = 1. Then SingleAssetReceive only when user receives and no other asset in tx. |
| **SingleAssetLock** | One user delta; `user_d < 0`; only one (owner, asset) pair has negative delta for that asset | ✅ Yes | User sends ETH to contract (no other sender of that asset) | None | — |
| **SingleAssetUnlock** | One user delta; `user_d > 0`; some other address has negative delta for that asset | ✅ Yes | User receives from contract (contract sends) | None | — |
| **SingleAssetMint** | One user delta; `supply_d > 0 && user_d > 0` | ✅ Yes | User mints (e.g. Transfer(0x0, user, amt)) | **Precedence:** We check mint/burn before lock/transfer/unlock/receive. Spec doesn’t order; we do. | Keep current order (mint/burn first) to avoid labeling mints as Receive. |
| **SingleAssetBurn** | One user delta; `supply_d < 0 && user_d < 0` | ✅ Yes | User burns | Same as mint | — |

### Tier 4 — Multi-Asset Exchange

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **AtomicMultiAssetExchange** | `is_success && asset_count == 2` (user deltas) and one delta < 0, one > 0 | ✅ Yes | Swap exactly two assets (e.g. Uniswap ETH↔USDC) | None | — |
| **MultiAssetExchange** | `is_success && asset_count >= 2`; in_assets and out_assets from user deltas; in ∩ out empty | ✅ Yes | WETH wrap (ETH out, WETH in), swap, bridge deposit (if both sides visible) | None | — |
| **BalancedAssetRotation** | `user_net_zero_all && internal_calls_present && !assets.is_empty() && derived.internal_value_traces`; `internal_value_traces = any_trace_with_value && user_eth==0 && traces.len()>1` | ⚠️ Partial | Internal ETH routing (e.g. bridge relayer), flash-loan style flow | **Tight:** Requires user ETH delta exactly 0. So user sending any ETH disqualifies. Correct for “user net zero + internal value movement.” **Gap:** “Internal transfers” in spec could include token-to-token; we only use trace value (ETH). | Document; optionally extend when we have token flow summary (all user deltas 0 + internal token moves). |

### Tier 5 — Basket / Receipt Algebra

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **AssetBasketDeposit** | `assets_out.len()>=1 && receipt_in.is_some() && !assets_out.contains(receipt_in)`; receipt_in = first asset user receives with positive supply_delta | ⚠️ Partial | User deposits ETH + USDC into vault, receives LP/receipt token | **receipt_in:** We require `supply_deltas.get(r)>0`. So receipt must be minted this tx. Spec: “r ∉ {a1…an}” and “Δ(user,r)>0” — doesn’t require mint. So pre-existing receipt received (e.g. transfer) wouldn’t get receipt_in. **Order:** We pick “first” in iteration for rec_in/rec_out; could be arbitrary. | Allow receipt_in when user receives an asset not in assets_out (optionally relax supply_delta>0 for “receipt” definition or document as “minted receipt only”). |
| **AssetBasketWithdrawal** | `receipt_out.is_some() && assets_in.len()>=1`; receipt_out = first asset user sends that is not in assets_in | ⚠️ Partial | User burns LP, receives ETH + USDC | receipt_out: “first in out_a not in in_a” — no supply check. Spec says “Δ(user,r)<0” and “∀ ai : Δ(user,ai)>0”. We don’t require receipt to be burned. | Align with spec; optionally require SupplyΔ(r)<0 for “withdrawal” semantics. |
| **AssetBasketRebalance** | `assets_out.len()>=1 && assets_in.len()>=1` and “any asset with user_delta==0” (has_receipt_zero) | ⚠️ Loose | User swaps A for B in a pool where they already have position (receipt unchanged) | Spec: “∃ a,b,r : Δ(user,a)<0, Δ(user,b)>0, Δ(user,r)=0”. We only require “some asset with zero user delta” plus at least one in and one out. So any 3+ asset tx with mixed signs can fire. **Over-triggering.** | Tighten: require at least one asset with zero user delta that is distinct from the sets of “in” and “out” assets used for deposit/withdrawal, or define receipt explicitly. |

### Tier 6 — Position Lifecycle

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **PositionOpen** | Has AssetBasketDeposit; receipt_in present; `supply_delta(receipt_in) > 0` | ✅ Yes | First deposit into pool (mint LP) | None | — |
| **PositionIncrease** | Has AssetBasketDeposit; receipt_in present; else branch (supply_delta not > 0) | ⚠️ Partial | Add liquidity to existing position (LP already existed) | Spec: “r existed before Tx” — we don’t have prior supply; we use “supply_delta(r) not > 0” as proxy (e.g. transfer of existing LP). So we approximate. | Document as L1 best-effort; true PositionIncrease needs historical supply. |
| **PositionDecrease** | Has AssetBasketWithdrawal; receipt_out present; `supply_delta(receipt_out) < 0` | ✅ Yes | Withdraw part of position (burn some LP) | Spec also “r not fully burned”; we don’t check. | Optional: require supply_delta > -prev_supply if we had it. |
| **PositionClose** | Not implemented (comment: requires prior supply, undecidable at L1) | ✅ N/A | Full withdrawal (burn all LP) | Intentionally omitted | Keep as-is or add when block-level/state is available. |

### Tier 7 — Protocol / Validator Level

| CBC | Exact condition in code | Spec match? | Example scenario | Bug / gap | Suggested improvement |
|-----|--------------------------|-------------|-------------------|-----------|------------------------|
| **ProtocolIssuance** | Omitted (block-level) | ✅ Intentional | Block reward to coinbase | Not tx-level in current design | — |
| **ProtocolPenalty** | Omitted | ✅ Intentional | Slashing | — | — |
| **ProtocolFeeExtraction** | Omitted | ✅ Intentional | Base fee burn / tip | — | — |

---

## 4. Step-by-Step: MetaMask/LiFi/Across Bridge Transaction

### Scenario (typical pattern)

- **Top-level:** User sends ETH (`tx.value`) to Meta Bridge (or LiFi/Across facade).
- **Internal:** delegatecalls; value is routed to AcrossFacetPacked (or similar), then to WETH contract’s `deposit()`.
- **Logs:** Many custom events (bridge, facet); one WETH `Deposit(address indexed dst, uint256 wad)`; **no** standard ERC20 `Transfer` (WETH mints via Deposit, not Transfer in this path).
- **Traces:** Top-level call + internal calls with value (bridge → facet → WETH).

### What `compute_derived()` does

1. **ETH:**  
   - `tx.value`: user → `tx.to` (bridge).  
   - Traces: each trace with `value` updates deltas (from → −value, to → +value). So bridge receives tx.value; then bridge → facet → WETH; WETH contract receives ETH in a trace.
2. **ERC20:**  
   - Only ERC20 `Transfer` logs are used; there are none, so no token deltas from Transfer.
3. **WETH-style Deposit:**  
   - We look for logs with `Deposit(dst, wad)` where `dst == tx.from` and the log’s contract received at least `wad` ETH in traces.  
   - **If** the bridge forwards the deposit so that the WETH contract emits `Deposit(dst=user, wad)` and the WETH contract received that ETH in a trace, we credit user with WETH: `(from_key, weth_token_key) += wad`, and add to `supply_deltas` for that token.

So:

- **Case A — Deposit(dst=user):**  
  User: ETH −X, WETH +X. So we get two assets with non-zero user delta → **MultiAssetExchange** (and possibly AtomicMultiAssetExchange if exactly 2). This matches “bridge deposit → wrap” semantics.

- **Case B — Deposit(dst=bridge or other):**  
  User: only ETH −X. One asset with non-zero user delta; user loses; “only user loses” for ETH (bridge gets + then − to WETH). So we get **SingleAssetLock**. That does **not** match the intended “bridge deposit” semantics (user is depositing into a protocol that will use WETH internally).

### Expected vs actual (summary)

| Scenario | Expected (spec / intent) | Current code |
|----------|---------------------------|--------------|
| Deposit(dst=user), same-chain wrap | MultiAssetExchange (ETH in, WETH in) | MultiAssetExchange ✅ |
| Deposit(dst=bridge), user only loses ETH | Arguably MultiAssetExchange or bridge-like; spec has no “bridge” class | SingleAssetLock (user only loses ETH, one loser) |

### Why discrepancies exist

1. **WETH detection is event-based and address-agnostic:** We don’t hardcode WETH address; we require (1) `Deposit(dst=tx.from, wad)` and (2) same contract received ≥ wad ETH in traces. So if the **emitter** of Deposit is not the contract that received ETH in traces (e.g. facet emits on behalf of WETH), we may not link ETH→WETH. Then user gets no WETH delta → SingleAssetLock.
2. **Native ETH aggregation is correct:** We aggregate all trace value; so user’s net ETH is correct. The issue is only whether we attribute a “wrapped” asset to the user when the bridge uses a different contract for the actual receive.
3. **SingleAssetReceive over-triggering:** Not the main issue here; the main issue is SingleAssetLock when we fail to detect the wrapped receipt.

**Recommendation for bridge txs:** Prefer classifying as MultiAssetExchange when user sends ETH and **any** contract in the trace tree both receives ETH and emits a mint-like event (e.g. Deposit) for the user, even if the emitter is not the same as the trace receiver (e.g. via delegatecall/proxy). That may require matching “ETH received by contract C” with “mint event (e.g. Deposit) for user emitted by C or by a contract called by C.”

---

## 5. Overall Assessment

### What works well

- **Failed / Success / NoOp** early exits and Tier 0 logic.
- **Tier 1:** Contract creation and selfdestruct from traces.
- **Tier 2:** PureContractCall, InternalExecutionChain, and best-effort StateMutationWithoutValue.
- **Tier 3:** Mint/burn/lock/transfer/unlock/receive logic and precedence (mint/burn first).
- **Tier 4:** AtomicMultiAssetExchange and MultiAssetExchange from user deltas; BalancedAssetRotation with conservative `internal_value_traces`.
- **Tier 5–6:** Basket and position logic in place; PositionClose correctly omitted at L1.
- **Derived:** Full ETH aggregation (tx.value + all trace value); WETH-style Deposit when emitter received ETH and dst=user; ERC20 Transfer only (no NFT); supply_deltas from Transfer(0x0,…) and (…,0x0).

### Major correctness issues

1. **SingleAssetReceive over-triggering:** Uses “exactly one asset with non-zero user delta” instead of “|A(Tx)| = 1”. So user receiving one token in a tx that also moves ETH can be labeled SingleAssetReceive; spec would not.
2. **Native ETH aggregation:** Implemented correctly (tx + traces). No bug; only basket/receipt and bridge cases depend on WETH detection.
3. **Basket receipt detection:** receipt_in requires positive supply_delta (minted receipt); spec doesn’t. Receipt received by transfer can be missed. receipt_out is “first out not in in_a” with no supply check — can be inconsistent.
4. **NO_OP:** Spec includes “no storage writes”; we can’t check. Otherwise logic is strict (no flow, no logs, no internal, trace_count≤1).
5. **Mint precedence:** Correctly applied (mint/burn before lock/transfer/unlock/receive).
6. **Bridge / WETH:** When Deposit is emitted by a different contract than the one receiving ETH in traces, we don’t credit user with WETH → SingleAssetLock instead of MultiAssetExchange.
7. **AssetBasketRebalance:** Too loose (“any asset with user_delta==0” + ≥1 in, ≥1 out) → false positives on generic multi-asset txs.

### Missing flags

- **Storage writes:** Not available from HyperSync (no state diff / opcode). StateMutationWithoutValue is best-effort (calldata + no flow + internal calls).
- **balanced_asset_rotation:** Not a TxDerived field; computed in classify from `internal_value_traces` (ETH-only). No token-level “internal movement” flag.

### Recommendations for robustness

1. **No hardcoding:** Keep no WETH address; keep event-based Deposit + trace ETH linkage; extend to “ETH received by any contract in call tree” and “mint-like event for user from that tree” for bridges.
2. **Single-asset definition:** For Tier 3, consider `derived.assets.len() == 1` so that SingleAsset* only when the whole tx touches one asset; document if we keep user-centric single-asset for product reasons.
3. **Basket receipt:** Define receipt consistently (e.g. “asset user receives that is not in assets_out” for deposit; “asset user sends not in assets_in” for withdrawal); optionally relax receipt_in to not require supply_delta>0 when we want “any receipt.”
4. **Rebalance:** Tighten so that the “zero-delta” asset is explicitly a receipt (e.g. not in the in/out sets used for deposit/withdrawal).
5. **Tests:** Add cases for: (1) user receives one token, tx has two assets → expect no SingleAssetReceive if we switch to |A(Tx)|=1; (2) bridge with Deposit(dst=bridge); (3) basket deposit with pre-existing receipt (transfer).

---

## 6. Bonus: DeFi Action → CBC Mapping (Summary)

| DeFi action | Primary CBC(s) | Notes |
|-------------|----------------|-------|
| ETH send (to EOA or contract) | SingleAssetLock or SingleAssetTransfer | Lock if only user loses ETH; Transfer if multiple senders. |
| ERC20 transfer (send only) | SingleAssetLock or SingleAssetTransfer | Same logic as ETH. |
| ERC20 receive only (e.g. airdrop) | SingleAssetReceive | Fires even if tx touches other assets (over-trigger if we use user_deltas only). |
| Uniswap swap (2 assets) | AtomicMultiAssetExchange, MultiAssetExchange | Two assets, one in one out. |
| Uniswap swap (3+ assets) | MultiAssetExchange | Multi-asset; in ∩ out empty. |
| Aave deposit (supply one asset) | SingleAssetLock (or MultiAssetExchange if receipt credited) | Lock if we only see asset out; basket if we see receipt. |
| Aave withdraw | SingleAssetUnlock or AssetBasketWithdrawal | Unlock if single asset from contract; basket if multiple assets out + receipt burn. |
| Flash loan (borrow + repay in same tx) | BalancedAssetRotation | User net zero; internal value movement. |
| LP add (e.g. Uniswap addLiquidity) | AssetBasketDeposit, PositionOpen (or PositionIncrease) | Multiple assets in, minted receipt. |
| LP remove | AssetBasketWithdrawal, PositionDecrease | Burn receipt, multiple assets out. |
| WETH wrap (deposit) | MultiAssetExchange (and Atomic if exactly 2) | ETH −, WETH +; WETH Deposit(dst=user) + trace ETH to same contract. |
| WETH unwrap (withdraw) | MultiAssetExchange | WETH −, ETH + (via Withdrawal event / trace). |
| Bridge deposit (ETH → bridge) | SingleAssetLock if no wrapped receipt attributed; MultiAssetExchange if WETH/receipt credited | Depends on whether we link Deposit(dst=user) and trace ETH to same contract or extend to facet/proxy. |

---

*Document generated from `src/cbc.rs`, `src/derived.rs`, and `docs/canonical_behavior_classes.md`.*
