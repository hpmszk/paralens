Yeah bro. If we strip away all the research fluff, **the first complete product we were converging toward is an incentive-program economic audit engine**.

The important part is that we are **not building another Sybil detector, campaign dashboard, or reward-distribution system.**

## 1. The product hypothesis

The core question is:

> **“Of the rewards a protocol paid, how much went toward activity that had genuine economic substance according to the program's own objectives?”**

So the product takes:

**Campaign rules → on-chain activity → economic reconstruction → reward attribution → leakage/manipulation analysis → auditable report**

The output isn't simply *“these wallets are bad.”*

It's more like:

> “$X of rewards went to activity that generated $Y of economically meaningful behavior, while $Z was associated with activity exhibiting characteristics such as round-tripping, recursive leverage, temporary liquidity, or other forms of manufactured activity.”

---

# 2. The first complete product

I'd define V1 around **six major capabilities**.

### A. Program-rule compiler

Input:

* campaign documentation
* governance proposal
* incentive formula
* eligibility requirements
* KPIs
* reward calculation
* exclusions/penalties
* campaign dates

We turn that into machine-readable rules.

For example:

```text
Program:
  reward_metric = TVL

Eligible:
  asset ∈ [USDC, USDT]
  chain = Base
  pool = X

Penalty:
  looping = penalized

Campaign:
  2025-02-01 → 2025-03-01
```

This is where something like **JEV/TypeSafe** could become interesting.

But importantly:

**JEV shouldn't determine whether something is economically real.**

It can help translate messy program language into typed predicates.

ParaLens remains responsible for reconstructing what actually happened.

---

# 3. Economic activity reconstruction

This is the heart of ParaLens.

Instead of looking at:

> Wallet → 500 transactions

we reconstruct:

> Wallet → capital → positions → counterparties → transformations → exposure → outcome

For each participant we want things like:

### Capital

* initial funding
* funding source
* capital deployed
* capital duration
* capital recycling

### Position

* deposits
* withdrawals
* LP positions
* borrowing
* repayment
* collateral
* leverage
* exposure over time

### Flow

* swaps
* transfers
* bridges
* flash loans
* internal loops
* counterparties

### Economic outcome

* net capital exposure
* fees paid
* fees generated
* realized PnL where possible
* gas costs
* reward earned
* reward / economic contribution

That's much closer to **economic accounting** than transaction decoding.

---

# 4. Manufactured-activity detectors

This is where our actual hypotheses live.

We don't say:

> “Loops = fraud.”

Instead we detect **patterns that may indicate manufactured activity**, then quantify them.

### Hypothesis #1 — Round-tripping

Example:

```text
USDC
 ↓
ETH
 ↓
USDC
```

Repeated many times.

Reported:

> $100M trading volume

Actual:

> perhaps only $100k net economic exposure.

So measure:

* gross volume
* net movement
* round-trip volume
* number of cycles
* cycle duration
* fees
* capital at risk

---

### Hypothesis #2 — Recursive lending activity

Example:

```text
deposit USDC
 ↓
borrow USDC
 ↓
deposit USDC
 ↓
borrow USDC
 ↓
...
```

This can create:

* larger supplied balances
* larger borrowed balances
* higher TVL
* more activity

without proportionally increasing independent capital.

So measure:

* recursive depth
* capital reuse
* independent capital
* gross supplied/borrowed
* net economic exposure
* time-in-position

---

### Hypothesis #3 — Temporary liquidity

A wallet adds huge liquidity shortly before a snapshot and removes it shortly afterward.

Reported:

> $10M TVL contribution

But:

> $10M existed for 17 minutes.

So calculate:

* capital amount
* duration
* snapshot proximity
* average exposure
* maximum exposure
* time-weighted exposure

This is particularly relevant for TVL-based incentives.

---

### Hypothesis #4 — Capital recycling across participants

Wallet A → B → C → A.

Or:

```text
funding wallet
      ↓
  participant A
      ↓
     DEX
      ↓
  participant B
      ↓
funding wallet
```

The goal is to determine whether supposedly independent activity is actually driven by the same capital/source.

This isn't necessarily Sybil detection.

It's:

> **economic relationship / capital-flow analysis.**

---

### Hypothesis #5 — Flash-loan / zero-duration activity

Some protocols intentionally reward activity that can be generated through flash loans or similar mechanisms.

So we measure:

* flash-loan involvement
* capital duration
* net exposure
* volume generated
* fees generated
* reward received

Again:

**not automatically bad.**

The campaign rules determine whether it matters.

---

### Hypothesis #6 — Incentive-driven behavior with no persistence

A participant appears during incentives and disappears immediately afterward.

Measure:

```text
before campaign
campaign
after campaign
```

Then compare:

* TVL
* volume
* users
* liquidity
* borrowing
* trading
* retention

This overlaps with what existing efficacy analytics already do.

That's important because **we need to prove ParaLens adds something beyond this.**

---

# 5. Reward attribution

This is the part that makes the analysis financially meaningful.

For each wallet:

```text
Wallet
Reward received
Reported contribution
Economic contribution
Manufactured-activity indicators
Capital deployed
Duration
Fees
Net exposure
```

Then:

### Reward efficiency

```text
reward / economic contribution
```

### Reward leakage

Something conceptually like:

```text
reward associated with low-substance activity
----------------------------------------------
total rewards
```

But the exact formula depends on the campaign.

---

# 6. "Weight, don't exclude"

This was one of the most important conclusions from the research.

We **don't want V1 to declare**:

> Wallet 0x123 = fraudulent.

Instead:

```text
Program contribution
        ↓
economic evidence
        ↓
rule-specific weighting
        ↓
reward allocation impact
```

For example:

| Wallet |  Reward | Economic evidence                  | Audit finding              |
| ------ | ------: | ---------------------------------- | -------------------------- |
| A      | $12,000 | $500k sustained exposure           | Strong                     |
| B      |  $8,000 | $400k volume, repeated round trips | Review                     |
| C      |  $6,000 | recursive lending                  | Penalized by program rules |
| D      |  $3,000 | 20-min liquidity spike             | Low substance              |

The exact labels would depend on the campaign.

**The system should explain why**, rather than produce a black-box score.

---

# 7. Evidence graph

This is where ParaLens could become genuinely differentiated.

For a suspicious contribution, the buyer should be able to drill into the evidence:

```text
Wallet
 │
 ├── funded by → Address X
 │
 ├── deposited → Protocol
 │
 ├── borrowed → Asset
 │
 ├── swapped → Asset
 │
 ├── redeposited → Protocol
 │
 ├── repeated → 47 times
 │
 └── received → $8,431 rewards
```

Then:

> **“Why did you classify this activity this way?”**

and the system can show the underlying transactions and reconstructed economic flow.

That's much more defensible than:

> “AI says this wallet is 83% suspicious.”

---

# 8. Campaign-level report

The final customer doesn't necessarily want a giant dashboard.

They want something like:

## Incentive Integrity Audit

**Campaign:** Base USDC/WETH Incentives
**Duration:** 30 days
**Rewards:** $1.2M

### Executive findings

```text
Total rewards                $1.20M

Rewards analyzed             $1.17M

Potential low-substance      $X
activity

Round-trip activity           $X
Recursive activity            $X
Temporary liquidity           $X
Other                         $X
```

Then:

### Where the money went

* top reward recipients
* concentration
* economic contribution
* capital sources
* activity patterns

### What happened economically

* actual TVL
* time-weighted TVL
* actual exposure
* volume
* fees
* retention
* post-campaign behavior

### Evidence

Wallet-by-wallet drilldowns.

---

# 9. The biggest hypotheses we're actually testing

This is more important than the feature list.

### Hypothesis A

**A meaningful percentage of incentive spend can go toward economically manufactured activity even after existing Sybil/eligibility filters.**

If false → product gets much weaker.

---

### Hypothesis B

**Economic-substance analysis catches cases that identity/Sybil systems don't.**

If:

> existing systems catch 95% of the meaningful leakage

then ParaLens isn't adding enough.

---

### Hypothesis C

**The difference matters financially.**

Finding weird wallets isn't enough.

We need something like:

> “Existing analysis says campaign generated $20M of useful activity. Our reconstruction shows $5M of reported activity came from economically circular/temporary behavior.”

Now there is potentially a financial reason to pay us.

---

### Hypothesis D

**Protocol treasuries/foundations care enough to pay for an independent audit.**

This is absolutely unproven.

The buyer hypothesis is:

> treasury / foundation / DAO

rather than:

> growth team running the campaign.

Because the growth team may have an incentive to report that their campaign worked.

---

### Hypothesis E

**The audit can be performed retrospectively.**

This is important.

We don't initially need to integrate into every incentive platform.

We can take:

```text
completed campaign
        ↓
rules
        ↓
chain data
        ↓
ParaLens
        ↓
audit
```

That makes the first product dramatically smaller.

---

# 10. What we explicitly DON'T build in V1

This is important because otherwise we accidentally become Torque/Absinthe/OpenBlock.

**No:**

* campaign creation
* reward distribution
* leaderboard
* incentive marketplace
* generic Sybil scoring
* identity platform
* wallet reputation
* campaign management SaaS
* generic blockchain analytics dashboard
* AI chatbot over blockchain data

The product is basically:

> **“Give us a completed incentive program. We'll reconstruct what actually happened economically and tell you where your incentive money went.”**

---

# 11. The first complete workflow

I'd make V1 literally this:

```text
                CAMPAIGN DOCUMENTS
                       │
                       ▼
               Program Rule Model
                       │
                       ▼
                  ParaLens
                       │
        ┌──────────────┼──────────────┐
        ▼              ▼              ▼
   Capital flows   Positions       Activity
        │              │              │
        └──────────────┼──────────────┘
                       ▼
             Economic Reconstruction
                       │
                       ▼
              Pattern Detection
                       │
                       ▼
                Reward Attribution
                       │
                       ▼
             ┌───────────────────┐
             │ Incentive Audit   │
             └───────────────────┘
                       │
             ┌─────────┴─────────┐
             ▼                   ▼
       Campaign findings    Wallet evidence
```

And the **one sentence product hypothesis** I'd keep in our head is:

> **Can ParaLens prove that incentive spend produced real economic activity rather than merely the on-chain metrics the program was designed to reward?**

That's the experiment.

And honestly bro, **that's much sharper than “build an incentive analytics product.”** The first thing I'd do is *not* build the full UI. I'd pick one completed campaign where we can get the payout/activity data and try to produce this audit end-to-end. If ParaLens discovers a financially material case that the existing report misses, **then we have something worth turning into a product.**
