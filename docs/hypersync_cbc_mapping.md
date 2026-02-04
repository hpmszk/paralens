From `hypersync_get_transactions + logs + traces` we have :

### Transaction

```
tx.hash
tx.from
tx.to
tx.value
tx.input
tx.status
tx.gas_used
tx.block_number

```

### Logs

```
log.address        // emitting contract
log.topics[]       // indexed topics
log.data

```

### Traces (critical)

```
trace.type         // CALL, CREATE, CREATE2, SELFDESTRUCT
trace.from
trace.to
trace.value
trace.depth
trace.input
trace.output

```

### Derived (computed)

```
Δ(address, asset)        // net balance diff
SupplyΔ(asset)          // total supply delta
internal_calls_present  // any trace.depth > 0
storage_writes_present  // trace.input != empty AND state change

```

---

# Tier 0 — Execution Reality

### FAILED_EXECUTION

```
tx.status == 0

```

---

### SUCCESSFUL_EXECUTION

```
tx.status == 1

```

---

### NO_OP_TRANSACTION

```
tx.status == 1
AND tx.input == "0x"
AND tx.value == 0
AND no logs
AND no traces except top-level CALL

```

---

# Tier 1 — Contract Lifecycle

### CONTRACT_CREATION

```
tx.to == null
OR
∃ trace.type ∈ {CREATE, CREATE2}

```

---

### SELF_DESTRUCT_EXECUTION

```
∃ trace.type == SELFDESTRUCT

```

---

# Tier 2 — Control & Execution (Asset-Free)

### PURE_CONTRACT_CALL

```
tx.input != "0x"
AND ∀ asset : Δ(tx.from, asset) == 0

```

---

### INTERNAL_EXECUTION_CHAIN

```
∃ trace.depth > 0

```

---

### STATE_MUTATION_WITHOUT_VALUE

```
tx.input != "0x"
AND ∀ asset : Δ(tx.from, asset) == 0
AND traces indicate SSTORE (state change)

```

> don’t need opcode-level SSTORE; successful CALL with no asset flow is sufficient.
> 

---

# Tier 3 — Single-Asset Value Movement

> Asset = ETH or token contract
> 

### SINGLE_ASSET_TRANSFER

```
|A(tx)| == 1
AND ∃ asset :
    Δ(tx.from, asset) < 0
AND ∃ addr ≠ tx.from :
    Δ(addr, asset) > 0

```

---

### SINGLE_ASSET_RECEIVE

```
|A(tx)| == 1
AND ∃ asset :
    Δ(tx.from, asset) > 0

```

---

### SINGLE_ASSET_LOCK

```
∃ asset, contract C :
    Δ(tx.from, asset) < 0
AND Δ(C, asset) > 0
AND no other address has Δ < 0 for asset

```

---

### SINGLE_ASSET_UNLOCK

```
∃ asset, contract C :
    Δ(tx.from, asset) > 0
AND Δ(C, asset) < 0

```

---

### SINGLE_ASSET_MINT

```
∃ asset :
    SupplyΔ(asset) > 0
AND Δ(tx.from, asset) > 0

```

Implementation detail:

- ERC20/721/1155 `Transfer(from=0x0)`
- OR supply diff via balance aggregation

---

### SINGLE_ASSET_BURN

```
∃ asset :
    SupplyΔ(asset) < 0
AND Δ(tx.from, asset) < 0

```

---

# Tier 4 — Multi-Asset Exchange Algebra

### ATOMIC_MULTI_ASSET_EXCHANGE

```
tx.status == 1
AND |A(tx)| == 2
AND ∃ asset a :
    Δ(tx.from, a) < 0
AND ∃ asset b :
    Δ(tx.from, b) > 0

```

---

### MULTI_ASSET_EXCHANGE

```
tx.status == 1
AND ∃ A_in, A_out :
    ∀ a ∈ A_in : Δ(tx.from, a) < 0
    ∀ b ∈ A_out : Δ(tx.from, b) > 0
AND A_in ∩ A_out == ∅
AND |A_in| ≥ 1
AND |A_out| ≥ 1

```

---

### BALANCED_ASSET_ROTATION

```
∀ asset ∈ A(tx) :
    Δ(tx.from, asset) == 0
AND ∃ internal transfers in traces/logs

```

---

# Tier 5 — Basket / Receipt Algebra

### ASSET_BASKET_DEPOSIT

```
∃ assets {a1..an}, receipt r :
    ∀ ai : Δ(tx.from, ai) < 0
AND Δ(tx.from, r) > 0
AND r ∉ {a1..an}

```

---

### ASSET_BASKET_WITHDRAWAL

```
∃ assets {a1..an}, receipt r :
    Δ(tx.from, r) < 0
AND ∀ ai : Δ(tx.from, ai) > 0

```

---

### ASSET_BASKET_REBALANCE

```
∃ assets a, b, receipt r :
    Δ(tx.from, a) < 0
AND Δ(tx.from, b) > 0
AND Δ(tx.from, r) == 0

```

---

# Tier 6 — Position Lifecycle (Receipt-Based)

### POSITION_OPEN

```
ASSET_BASKET_DEPOSIT
AND SupplyΔ(receipt) > 0

```

---

### POSITION_INCREASE

```
ASSET_BASKET_DEPOSIT
AND receipt existed pre-tx

```

---

### POSITION_DECREASE

```
ASSET_BASKET_WITHDRAWAL
AND SupplyΔ(receipt) < 0
AND receipt supply not zero

```

---

### POSITION_CLOSE

```
ASSET_BASKET_WITHDRAWAL
AND SupplyΔ(receipt) == -previous_total_supply

```

---

# Tier 7 — Protocol / Validator Level (L1 Only)

### PROTOCOL_ISSUANCE

```
block.coinbase receives ETH
AND source is protocol issuance

```

(HyperSync: block reward attribution)

---

### PROTOCOL_PENALTY

```
validator balance decreases
AND enforced by consensus (slash)

```

---

### PROTOCOL_FEE_EXTRACTION

```
tx.from loses ETH
AND base fee burned OR priority fee paid

```

---