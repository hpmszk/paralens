Can generate **only** from HyperSync-accessible data:

- tx
- receipt
- logs
- call traces
- balance deltas
- supply deltas
- execution status

---

> These are equivalence classes of execution-local asset-flow graphs.
> 
> 
> Every class below is:
> 
> - decidable from **one transaction**
> - protocol-agnostic
> - non-heuristic
> - non-semantic
> - composable upward

---

## **Foundational Definitions**

Let:

- `Tx` = one Ethereum transaction
- `status(Tx)` ∈ {SUCCESS, REVERT}
- `A(Tx)` = set of all assets touched (ETH + token contracts)
- `Addr(Tx)` = all addresses touched
- `Δ(x, a, Tx)` = net balance delta of asset `a` for address `x`
- `SupplyΔ(a, Tx)` = total supply delta of asset `a`
- `Atomic(Tx) := status(Tx) == SUCCESS`

All of the above should compute from HyperSync response

---

# **Tier 0 — Execution Reality (Must Exist)**

These are orthogonal to asset movement.

### **1. FAILED_EXECUTION**

```
status(Tx) == REVERT

```

---

### **2. SUCCESSFUL_EXECUTION**

```
status(Tx) == SUCCESS

```

---

### **3. NO_OP_TRANSACTION**

```
status == SUCCESS
AND Tx.input == empty
AND ∀ a : Δ(user, a) = 0
AND no logs
AND no storage writes

```

---

# **Tier 1 — Contract Lifecycle**

### **4. CONTRACT_CREATION**

```
Tx.to == null
OR trace.type ∈ {CREATE, CREATE2}

```

---

### **5. SELF_DESTRUCT_EXECUTION**

```
∃ trace.type == SELFDESTRUCT

```

---

# **Tier 2 — Control & Execution (Asset-Free)**

### **6. PURE_CONTRACT_CALL**

```
Tx.input ≠ empty
AND ∀ a ∈ A(Tx) : Δ(user, a) = 0

```

---

### **7. INTERNAL_EXECUTION_CHAIN**

```
∃ trace.depth > 0

```

---

### **8. STATE_MUTATION_WITHOUT_VALUE**

```
∃ storage write
AND ∀ a : Δ(user, a) = 0

```

> This is the only governance-like primitive allowed at L1.
> 

---

# **Tier 3 — Single-Asset Value Movement**

### **9. SINGLE_ASSET_TRANSFER**

```
|A(Tx)| = 1
AND ∃ a :
  Δ(user, a) < 0
AND ∃ v :
  Δ(v, a) > 0

```

---

### **10. SINGLE_ASSET_RECEIVE**

```
|A(Tx)| = 1
AND ∃ a :
  Δ(user, a) > 0

```

---

### **11. SINGLE_ASSET_LOCK**

```
∃ a, C :
  Δ(user, a) < 0
AND Δ(C, a) > 0
AND no other address loses asset a

```

---

### **12. SINGLE_ASSET_UNLOCK**

```
∃ a, C :
  Δ(user, a) > 0
AND Δ(C, a) < 0

```

---

### **13. SINGLE_ASSET_MINT**

```
∃ a :
  SupplyΔ(a) > 0
AND Δ(user, a) > 0

```

---

### **14. SINGLE_ASSET_BURN**

```
∃ a :
  SupplyΔ(a) < 0
AND Δ(user, a) < 0

```

---

# **Tier 4 — Multi-Asset Exchange Algebra**

> These replace swap, liquidity, bridge, etc.
> 
> 
> They are purely algebraic.
> 

---

### **15. ATOMIC_MULTI_ASSET_EXCHANGE**

```
Atomic(Tx)
AND ∃ a ≠ b :
  Δ(user, a) < 0
AND Δ(user, b) > 0
AND |A(Tx)| = 2

```

---

### **16. MULTI_ASSET_EXCHANGE**

```
Atomic(Tx)
AND ∃ A_in, A_out :
  ∀ a ∈ A_in : Δ(user, a) < 0
  ∀ b ∈ A_out : Δ(user, b) > 0
AND A_in ∩ A_out = ∅
AND |A_in| ≥ 1
AND |A_out| ≥ 1

```

---

### **17. BALANCED_ASSET_ROTATION**

```
∀ a ∈ A(Tx) :
  Δ(user, a) = 0
AND ∃ internal transfers

```

---

# **Tier 5 — Basket / Receipt Algebra**

> Receipt ≠ semantic token
> 
> 
> Receipt = **any minted/burned asset coupled to other flows**
> 

---

### **18. ASSET_BASKET_DEPOSIT**

```
∃ {a1…an}, r :
  ∀ ai : Δ(user, ai) < 0
AND Δ(user, r) > 0
AND r ∉ {a1…an}

```

---

### **19. ASSET_BASKET_WITHDRAWAL**

```
∃ {a1…an}, r :
  Δ(user, r) < 0
AND ∀ ai : Δ(user, ai) > 0

```

---

### **20. ASSET_BASKET_REBALANCE**

```
∃ a, b, r :
  Δ(user, a) < 0
AND Δ(user, b) > 0
AND Δ(user, r) = 0

```

---

# **Tier 6 — Position Lifecycle (Still L1-Provable)**

> No protocol meaning, only receipt lifecycle.
> 

---

### **21. POSITION_OPEN**

```
ASSET_BASKET_DEPOSIT
AND SupplyΔ(r) > 0

```

---

### **22. POSITION_INCREASE**

```
ASSET_BASKET_DEPOSIT
AND r existed before Tx

```

---

### **23. POSITION_DECREASE**

```
ASSET_BASKET_WITHDRAWAL
AND SupplyΔ(r) < 0
AND r not fully burned

```

---

### **24. POSITION_CLOSE**

```
ASSET_BASKET_WITHDRAWAL
AND SupplyΔ(r) == −previous_supply(r)

```

---

# **Tier 7 — Protocol / Validator Level (Strict L1)**

### **25. PROTOCOL_ISSUANCE**

```
SupplyΔ(ETH) > 0
AND beneficiary == validator

```

---

### **26. PROTOCOL_PENALTY**

```
Δ(validator, a) < 0
AND enforced by consensus rules

```

---

### **27. PROTOCOL_FEE_EXTRACTION**

```
Δ(user, ETH) < 0
AND base fee burned OR tip paid

```

---

# **(Impossible at Layer-1)**

These are **explicitly excluded**:

| Removed Class | Reason |
| --- | --- |
| COLLECTIVE_STATE_MUTATION | requires multi-tx aggregation |
| META_TRANSACTION_RELAYED | intent inference |
| GOVERNANCE_VOTE / PROPOSE | semantic ABI meaning |
| STAKE / UNSTAKE | protocol interpretation |
| CLAIM_REWARD | deferred causality |
| SWAP | semantic alias |
| LIQUIDITY_ADD / REMOVE | protocol naming |
| BRIDGE_IN / OUT | cross-chain causality |
| MEV_PAYMENT | block-level searcher graph |

---

#