---

## 1. What Paralens Is Actually Doing (One Sentence)

> Paralens converts raw blockchain activity into deterministic, explainable behavioral facts and rule-based risk signals for any on-chain entity.
> 

It does **not** judge intent, legality, or morality.

It **does** describe *what an entity does, how consistently it does it, and how unusual that behavior is*.

---

## 2. Fundamental Analysis Unit

### Entity Types

- EOA (wallet)
- Smart contract
- Transaction (for evidence inspection)

### Observation Model

All intelligence is derived from:

```
(entity, actions, time windows)

```

No off-chain data is required.

---

## 3. Canonical Action Model (Foundation)

Everything starts from **normalized actions**.

Each action represents a **value-relevant on-chain event**.

Examples:

- native transfer
- ERC20 transfer
- swap
- bridge interaction
- contract call
- internal call

This abstraction allows:

- chain-agnostic rules
- deterministic replay
- uniform metrics

---

## 4. Behavioral Dimensions (What We Observe)

Paralens behavior analysis is divided into **six orthogonal dimensions**.

Each dimension answers a specific question.

---

## 5. Dimension 1 — Activity & Temporal Behavior

### Question Answered

> How does this entity operate over time?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `tx_count(window)` | Number of actions |
| `inter_tx_mean` | Avg time between actions |
| `inter_tx_std` | Variance of timing |
| `burst_ratio` | % of actions in short bursts |
| `activity_entropy` | Predictability of timing |
| `active_hours_ratio` | Fraction of hours with activity |

### Why It’s Useful

- Bots, scripts, and humans have **very different temporal signatures**
- Risk often correlates with **sudden bursts** or **machine-like regularity**
- Detects automation *without guessing intent*

---

## 6. Dimension 2 — Flow & Value Movement

### Question Answered

> Does value accumulate, pass through, or cycle?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `total_in` | Value received |
| `total_out` | Value sent |
| `net_flow` | In − Out |
| `flow_symmetry` | min(in, out) / max(in, out) |
| `receive_to_send_latency` | Time between in → out |
| `passthrough_ratio` | % value forwarded |

### Why It’s Useful

- Identifies **routers, relayers, mixers, wash-like patterns**
- Separates **holding wallets** from **operational wallets**
- Critical for tracing risk propagation

---

## 7. Dimension 3 — Counterparty Structure

### Question Answered

> Who does this entity interact with, and how concentrated is that interaction?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `unique_counterparties` | Distinct addresses |
| `top_counterparty_share` | % volume to top counterparty |
| `counterparty_entropy` | Distribution spread |
| `repeat_interaction_rate` | Reuse frequency |
| `loop_detection` | Cycles detected |

### Why It’s Useful

- Detects **hub-and-spoke**, **star**, **circular** structures
- Flags **coordination** without assuming collusion
- Reveals operational dependencies

---

## 8. Dimension 4 — Asset Behavior

### Question Answered

> What assets does this entity touch, and how diversified is it?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `unique_assets` | Number of assets |
| `dominant_asset_ratio` | Share of top asset |
| `asset_turnover_rate` | Speed of asset changes |
| `native_vs_token_ratio` | ETH vs ERC20 usage |

### Why It’s Useful

- Bots, bridges, traders, and treasuries have distinct profiles
- Sudden asset explosions often precede risk events
- Helps contextualize other behaviors

---

## 9. Dimension 5 — Contract & Protocol Interaction

### Question Answered

> Is this entity protocol-centric or free-form?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `unique_contracts` | Contracts touched |
| `router_interaction_ratio` | DEX router usage |
| `bridge_interaction_ratio` | Bridge usage |
| `protocol_concentration` | Dependency on one protocol |

### Why It’s Useful

- Identifies **DEX traders**, **LP bots**, **bridges**, **infra wallets**
- Distinguishes protocol actors from end users
- Enables protocol-level monitoring

---

## 10. Dimension 6 — Execution Semantics

### Question Answered

> How are transactions executed under the hood?
> 

### Metrics Computed

| Metric | Description |
| --- | --- |
| `gas_used_mean` | Avg gas |
| `gas_variance` | Optimization patterns |
| `internal_call_depth` | Call stack depth |
| `revert_rate` | Failed execution ratio |
| `proxy_usage` | Delegatecall patterns |

### Why It’s Useful

- Bots optimize gas differently than humans
- Complex call trees indicate orchestration
- Reverts correlate with exploit attempts or automation

---

## 11. What a Rule Is (Formal Definition)

A **rule** is a deterministic evaluator:

```
Rule(entity_metrics, window, thresholds) → signal

```

### Rule Properties

- Stateless
- Windowed
- Versioned
- Replayable
- Explainable
- Threshold-based

---

## 12. Rule Families (Core Intelligence)

### A. Velocity Rules

Detect speed and automation.

Examples:

- HIGH_TX_FREQUENCY
- BURST_ACTIVITY
- CLOCKED_EXECUTION

---

### B. Flow Structure Rules

Detect value movement patterns.

Examples:

- PASSTHROUGH_WALLET
- FLOW_SYMMETRY
- RAPID_RECEIVE_SEND

---

### C. Counterparty Rules

Detect coordination and structure.

Examples:

- HUB_AND_SPOKE
- COUNTERPARTY_LOOP
- HIGH_CONCENTRATION

---

### D. Asset Behavior Rules

Detect unusual asset usage.

Examples:

- ASSET_EXPLOSION
- SINGLE_ASSET_DEPENDENCY
- RAPID_ASSET_ROTATION

---

### E. Protocol Interaction Rules

Detect operational roles.

Examples:

- DEX_ROUTER_LIKE
- BRIDGE_HEAVY_USAGE
- SINGLE_PROTOCOL_OPERATOR

---

### F. Change Detection Rules

Detect behavioral shifts.

Examples:

- DORMANT_TO_ACTIVE
- SUDDEN_VOLUME_SPIKE
- BEHAVIORAL_REGIME_CHANGE

---

## 13. Rule Explanation

### Rule: `RAPID_PASSTHROUGH_V1`

**Definition**

Entity forwards ≥80% of received value within 5 minutes.

**Metrics Used**

- receive_to_send_latency
- passthrough_ratio

**Thresholds**

```
passthrough_ratio ≥ 0.8
latency ≤ 300s

```

**Signal Output**

```json
{
  "rule_id": "RAPID_PASSTHROUGH_V1",
  "score": 0.85,
  "evidence": ["tx1", "tx2"]
}

```

**Why Useful**

- Identifies relayers, mixers, bridges, laundering-adjacent patterns
- No accusation — purely behavioral

---

## 14. Risk Aggregation (Explainable)

Risk is **not a model output**.

It is an aggregation of:

- triggered rules
- severity ranges
- rule confidence

Example:

```
risk_score =
Σ(rule_score × rule_weight) / Σ(weights)

```

Mapped to labels:

- Low
- Medium
- Suspicious
- High-Risk

Every component is traceable.

---

## 15. Explainability Model

Every output includes:

- rule IDs
- metric values
- thresholds crossed
- raw transaction evidence

This enables:

- audits
- disputes
- replay
- regulator review

---

[Conclusion](https://www.notion.so/Conclusion-2fbc6d252b778011a8dedd397e0a3425?pvs=21)

##