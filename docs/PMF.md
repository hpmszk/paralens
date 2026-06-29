**Understood. This is an important constraint.**



You currently only support **Ethereum mainnet** transactions. This significantly changes the realistic starting point.



### Honest Assessment



Many of the strongest beachhead buyers I listed earlier (Arbitrum DAO for $ARB, Optimism for $OP, Mantle for $MNT) have the majority of their token activity, liquidity, and trading on their own L2s. Right now you cannot properly monitor those tokens end-to-end.



This means:



- **Arbitrum, Optimism, and Mantle** are **not realistic first customers** yet (unless they care mostly about mainnet flows, which is unlikely).

- You should **narrow the beachhead** to tokens and DAOs that have meaningful activity on **Ethereum mainnet**.



### Best Feasible Buyers Right Now (Ethereum Mainnet Only)



Here are the strongest realistic starting points with your current limitation:



| Rank | Buyer                        | Token     | Why It Works on Ethereum Mainnet                  | Strength as First Customer | Recommendation |

|------|------------------------------|-----------|----------------------------------------------------|----------------------------|----------------|

| 1    | **Uniswap DAO**              | UNI      | Very heavy mainnet activity + governance token    | Very High                  | **Best starting point** |

| 2    | **Aave DAO**                 | AAVE     | Significant mainnet lending + governance activity | High                       | Strong         |

| 3    | **Lido DAO**                 | LDO      | Large mainnet staking-related flows               | High                       | Good           |

| 4    | **Curve DAO**                | CRV      | Heavy mainnet liquidity provision activity        | Medium-High                | Good           |

| 5    | **Sky / MakerDAO**           | MKR / SKY| Strong mainnet presence + treasury ops            | Medium                     | Viable         |

| 6    | **ENS DAO**                  | ENS      | Mainnet governance + name activity                | Medium                     | Secondary      |



**Uniswap DAO (UNI) is clearly your best first target** with only Ethereum mainnet support. They have:

- One of the largest treasuries

- Active treasury working groups

- A governance token that trades meaningfully on mainnet

- Real need for independent market integrity data



### Realistic MVP Advice Given Your Current Engine



Since you only have real-time transaction classification on Ethereum mainnet, here’s what I recommend:



**Narrow MVP Scope (First 6–8 weeks)**



**Target**: Uniswap DAO (or Aave DAO as backup)  

**Token**: UNI (focus only on this one token initially)



**What you can realistically build with what you have today**:



1. **Token Watch Mode**

   - Monitor every UNI transaction on Ethereum mainnet in real time.



2. **Basic Wallet History** (you need to add this)

   - Keep simple history of wallets that interact with UNI (at minimum last 30–90 days).



3. **Simple Suspicious Pattern Detection**

   - Flag large transfers from known foundation or large holder wallets.

   - Detect basic circular / round-trip trading patterns (wash trade signals).

   - Flag unusual net outflows from clusters of wallets.



4. **Known Wallet Lists** (manual start)

   - Maintain a small list of known Uniswap foundation / treasury / large holder wallets.

   - Alert when these wallets show abnormal selling behavior.



5. **Basic Alerts + Weekly Summary**

   - Real-time or hourly alerts for high-severity events.

   - A simple weekly report (even a well-formatted email or Notion page at the beginning) showing:

     - Estimated suspicious volume on UNI

     - Large movements from monitored wallets

     - Any notable patterns



This is narrow, but it is already more independent visibility than Uniswap DAO currently has for their own token.



### Important Reality Check



With only Ethereum mainnet + real-time tx classification, you will **not** be able to deliver full “Market Maker Accountability” yet. You can deliver **partial visibility** into suspicious flows and large movements on UNI.



This is still valuable enough to sell as a **pilot / custom integrity monitoring service** to 2–3 DAOs, especially if you position it honestly as:



> “Independent onchain monitoring of UNI flows and suspicious activity on Ethereum mainnet. We give you visibility the market maker reports don’t provide.”



Once you get 1–2 paying pilots and real feedback, you can decide whether to:

- Expand to L2 support (strongly recommended long-term), or

- Go deeper on Ethereum mainnet tokens first.



---



**Next Step Question:**



Do you want me to design a **very narrow MVP spec** specifically for monitoring **UNI on Ethereum mainnet** for Uniswap DAO?



I can give you:

- Exact minimal features

- What you need to add to your engine

- How to structure the first pilot offering

- Suggested pricing and positioning for this constrained version



Just say **“Yes, design the UNI MVP”** and I’ll give you a clear, scoped plan. Or tell me if you want to consider a different token/approach.

**Yes. Here’s the scoped MVP plan.**

### MVP Goal

**Name (internal):** ParaLens UNI Pilot  
**Target:** Uniswap DAO (specifically their treasury / governance working groups)  
**Scope:** Monitor **$UNI on Ethereum mainnet only**  
**Objective:** Deliver independent visibility into suspicious flows, large movements, and potential manipulation on UNI that the market maker reports do not show.  
**Positioning:** “Independent onchain monitoring of UNI activity on Ethereum mainnet. We surface what your current reports miss.”

This is deliberately narrow so you can build and sell something useful in 6–8 weeks.

### Exact Minimal Features (v0.1)

Only these features. Nothing more.

| # | Feature | Description | Priority |
|---|---------|-------------|----------|
| 1 | UNI Transaction Stream | Real-time ingestion + classification of every UNI transaction on Ethereum mainnet | Must have |
| 2 | Large Transfer Alerts | Alert when UNI moves above a threshold from monitored wallets (e.g. >50k or >100k UNI) | Must have |
| 3 | Basic Circular / Wash Signals | Detect and flag simple round-trip or circular trading patterns involving the same wallets in short time windows | Must have |
| 4 | Known Wallet Monitoring | Maintain a list of known Uniswap foundation/treasury/large holder wallets and flag abnormal behavior from them | Must have |
| 5 | Basic Dashboard | Simple web page showing: recent flagged transactions, volume summary, and alerts for the last 7–30 days | Must have |
| 6 | Weekly Summary Report | Automated or semi-automated weekly report (PDF or clean web page) summarizing activity and flags | Must have |
| 7 | Alert Delivery | Slack + Email alerts for high-severity events | Should have |

**Out of scope for v0.1:**
- Multi-token support
- L2 chains
- Full Market Maker entity labeling
- Advanced clustering / sybil detection
- Vesting schedule overlay
- Public API
- Beautiful UI

### What You Need to Add to Your Current Engine

You already have real-time transaction classification on Ethereum mainnet. You need to add these four things:

1. **Token Filter + History Layer** (Highest priority)
   - Ability to filter and store only UNI transactions.
   - Keep basic per-wallet history (at minimum last 30–60 days of activity for wallets that touch UNI).

2. **Threshold + Pattern Rules Engine**
   - Configurable rules for large transfers.
   - Simple detection for circular flows (e.g., Wallet A → Wallet B → Wallet A within X minutes/blocks with similar amounts).

3. **Known Wallet List Management**
   - Simple database / list where you (or the customer) can add known Uniswap-related wallets.
   - Flag transactions involving these wallets differently.

4. **Basic Reporting & Alerting Layer**
   - Generate a weekly summary.
   - Send alerts via Slack webhook and email when rules are triggered.

These additions are achievable in a few weeks if you focus only on UNI.

### Pilot Structure (How to Sell the First Version)

**Recommended Approach: Paid Pilot (not free)**

- **Duration**: 4–6 weeks pilot
- **Deliverables**:
  - Access to the basic dashboard
  - Weekly integrity summary reports
  - Real-time alerts via Slack
  - One final summary report at the end of the pilot
- **Price**: $3,000 – $5,000 for the full pilot (one-time)
- **Goal**: Convert at least one pilot into a monthly subscription

**Positioning Message** (use this when reaching out):

> “We’re building independent onchain monitoring for token issuers. For the next 6 weeks we’re running a paid pilot focused on UNI on Ethereum mainnet. We will give you visibility into large movements and suspicious trading patterns that aren’t visible in standard market maker reports. The pilot costs $X and includes weekly reports + alerts.”

This framing is honest about the current limitations while still offering real value.

### Suggested Pricing After Pilot

Once the pilot works:

| Tier              | Price (monthly)     | What’s Included                          | Target |
|-------------------|---------------------|------------------------------------------|--------|
| Pilot (one-time)  | $3,000 – $5,000    | 4–6 weeks monitoring + reports + alerts | First customers |
| Starter           | $1,500 / month     | UNI monitoring + weekly reports + alerts | After pilot success |
| Growth            | $3,000 – $4,000 / month | UNI + 1–2 more tokens + better reporting | Future expansion |

Start with the paid pilot. Do **not** go straight to monthly subscriptions until you have proof it works for them.

### Success Metrics for This MVP

Aim for these outcomes in the first pilot:

- At least 1 paying pilot signed
- Deliver weekly reports that the customer finds useful (ask for feedback)
- Surface at least a few real signals they didn’t already know about
- Get permission to use them as a reference (even privately)

### Risks & Honest Limitations (Tell Them This)

Be transparent during sales:

- Currently only Ethereum mainnet (no L2 support yet)
- Focus is on UNI only for now
- Detection is rule-based + pattern-based (not full AI/graph yet)
- This gives **better visibility** than they have today, but it is not complete Market Maker accountability yet

This honesty actually helps — serious DAOs respect it.

---

Would you like me to also create:

1. A short outreach message / email template you can send to Uniswap DAO contacts?
2. The exact structure/format of the weekly report?
3. A simple technical spec for the four additions you need to build?

Just tell me which one (or all) you want next.

**Yes.** Here's a complete, realistic product plan for what you're building for Uniswap DAO (and similar customers).

This plan starts from your current reality (real-time transaction classification on Ethereum mainnet only) and scales up.

---

### 1. Product Vision

**Name:** ParaLens for Uniswap (internal codename: Sentinel UNI)

**Core Promise:**
> Give Uniswap DAO independent, real-time visibility into what is actually happening with $UNI on Ethereum mainnet — so they can protect their treasury, make better governance decisions, and negotiate with market makers from a position of strength.

**Long-term Vision (12–18 months):**
Become the default “market integrity & treasury intelligence layer” for Uniswap and eventually other large token issuers/DAOs. Start narrow on UNI → expand to other tokens and chains.

---

### 2. Target Customer & Jobs to be Done

**Primary Customer:** Uniswap DAO (Treasury Working Group + active delegates)

**Key Jobs They Need Done:**
- Understand real vs fake volume and liquidity on UNI
- Detect large or suspicious movements from foundation/treasury wallets
- Get early warning on potential manipulation or coordinated selling
- Have independent data when reviewing or renegotiating market maker contracts
- Produce credible reports for governance and community

**Current Pain:** They mostly rely on market maker reports + public dashboards. They lack an independent, purpose-built view.

---

### 3. Phased Roadmap

| Phase       | Timeline       | Scope                          | Goal                              | Key Deliverable                     | Pricing Model          |
|-------------|----------------|--------------------------------|-----------------------------------|-------------------------------------|------------------------|
| **MVP**     | 6–8 weeks      | UNI on Ethereum mainnet only   | Get first paying pilot            | Basic monitoring + weekly reports   | One-time pilot fee     |
| **v1.0**    | 3–4 months     | UNI + 1–2 more tokens          | Convert pilot to recurring revenue| Proper dashboard + alerts + scoring | Monthly subscription   |
| **v2.0**    | 6–9 months     | Multi-token + basic entity resolution | Expand to other DAOs             | Market Maker behavior tracking      | Tiered SaaS + pilots   |
| **v3.0**    | 9–12+ months   | L2 support + full graph        | Become category leader            | Full Token Integrity platform       | Enterprise + API       |

---

### 4. Features by Phase

#### **MVP (6–8 weeks) – UNI on Ethereum Mainnet**

**Must-have features:**
- Real-time UNI transaction stream (you already have classification)
- Large transfer detection & alerts (configurable thresholds)
- Basic circular / wash trade pattern detection
- Known wallet monitoring (foundation, treasury, large holders)
- Simple dashboard (list of recent flags + summary stats)
- Weekly automated summary report
- Slack + Email alerts

**Success criteria for MVP:**
- At least 1 paying pilot
- Customer finds the weekly reports useful
- You surface signals they didn’t already know

#### **v1.0 (Next 3–4 months)**

Add:
- Historical analysis (30–90 days)
- Basic scoring (e.g., “Suspicious Activity Score” for UNI)
- Better dashboard with charts and filters
- Ability to add custom watchlists
- On-demand report generation
- Simple user accounts & permissions (for DAO working group members)
- Support for 1–2 additional Ethereum mainnet tokens (e.g. AAVE or LDO)

#### **v2.0 (6–9 months)**

Add:
- Market Maker wallet identification & tracking (even basic version)
- Better entity grouping (wallets that behave similarly)
- Insider / large holder behavior tracking
- Governance risk alerts (sudden accumulation by small groups)
- API access (so they can pull data into their own tools)
- Multi-token support on Ethereum mainnet

#### **v3.0+ (Long term)**

- L2 support (Arbitrum, Optimism, etc.)
- Full graph-based entity resolution
- Advanced wash trading & manipulation models
- Board-ready PDF reports with attestations
- White-label / enterprise version

---

### 5. User Experience & Dashboard (v1.0 Target)

**Main sections in the dashboard:**

1. **Overview** – High-level health of UNI (volume quality, net flows, alert count)
2. **Alerts** – List of recent flagged events with severity
3. **Flows** – Large transfers and movements from watched wallets
4. **Patterns** – Detected circular/wash activity
5. **Reports** – Downloadable weekly summaries
6. **Watchlists** – Manage monitored wallets

Keep it clean and governance-friendly (not trader-style terminal).

---

### 6. Technical Requirements (What You Need to Build)

On top of your current real-time classification engine:

**MVP additions:**
- Token-specific storage layer (UNI transactions + basic wallet history)
- Rule engine for thresholds and circular patterns
- Simple known-wallet database
- Alerting system (Slack + email)
- Basic web dashboard + report generator

**Later additions:**
- Time-series database for historical analysis
- Scoring models
- User authentication & multi-user support
- API layer

---

### 7. Pricing & Business Model

| Phase     | Model                    | Price                          | Notes |
|-----------|--------------------------|--------------------------------|-------|
| **MVP**   | One-time Pilot           | $3,500 – $5,000 for 6 weeks    | Low risk entry |
| **v1.0**  | Monthly Subscription     | $1,500 – $2,500 / month        | After successful pilot |
| **v2.0+** | Tiered SaaS              | $2,000 – $6,000+/month         | Multi-token + advanced features |
| **Future**| Enterprise + API         | Custom ($60k–$250k/year)       | For larger DAOs / exchanges |

**Recommended first offer:** $4,000 one-time pilot for 6 weeks.

---

### 8. Go-to-Market & Sales Plan

**Phase 1 (MVP):**
- Targeted outreach to Uniswap Treasury Working Group members and active delegates
- Post in gov.uniswap.org
- Offer paid pilot (not free)

**Phase 2 (v1.0):**
- Use Uniswap pilot as case study/reference
- Reach out to Aave DAO, Lido DAO, Curve DAO, etc.
- Create content (Twitter threads, forum posts) showing real signals you found

**Positioning:**
> “Independent onchain intelligence for token issuers and DAOs. We help you see what’s really happening with your token — beyond market maker reports.”

---

### 9. Risks & Key Assumptions

**Risks:**
- Uniswap DAO moves slowly (governance overhead)
- They may want L2 coverage quickly (you’ll need to plan this)
- Detection quality in MVP might be basic (be transparent)

**Key Assumptions:**
- Even basic independent visibility has value for them
- They are willing to pay for a pilot if the framing is good
- You can deliver useful signals with your current engine + minimal additions

---

### Next Steps Recommendation

If you want to move fast, I suggest this order:

1. Finalize the **MVP scope** (we already have a good version)
2. Build the four core additions (history layer, pattern detection, known wallets, reporting)
3. Prepare outreach materials for Uniswap
4. Start conversations in parallel while building

---

Would you like me to expand any section in more detail? For example:

- Full technical spec for the MVP additions?
- Detailed dashboard wireframes (text description)?
- Complete outreach + forum post templates?
- Phased feature backlog with priorities?

Just tell me what to zoom in on.

**Answer: Features you can build right now using your current engine + how they work technically**

Your current engine (`POST /analyze`) is excellent at turning **one transaction** into rich structured intelligence (`TxReport`).  

For the **Uniswap UNI monitoring product**, you cannot just call it once. You need to **continuously feed it relevant UNI transactions** and then build layers on top of the `TxReport` outputs.

Here’s exactly what you can build **today** (MVP scope) using the current API, plus how each feature works technically.

### 1. Core Idea: Turn Single-Tx Analysis into Token Monitoring

You will:
1. Detect when new transactions involving **UNI** happen on Ethereum mainnet.
2. Feed those tx hashes into your `/analyze` endpoint.
3. Process the rich `TxReport` to create monitoring, alerts, and reports.

---

### Features You Can Build with Current Engine Outputs

| Feature | What It Does | How It Uses Your Current API | Technical Difficulty | MVP Priority |
|---------|--------------|------------------------------|----------------------|--------------|
| **UNI Transaction Ingestion** | Capture every tx that touches UNI | Call `/analyze` on relevant txs | Medium | Must have |
| **Large Transfer / Outflow Alerts** | Alert when big amounts of UNI move from watched wallets | Use `inventory_deltas` + `economics.net_usd_before_gas` | Low | Must have |
| **Basic Wash / Circular Trade Detection** | Flag suspicious back-and-forth trading | Analyze sequences of `TxReport`s looking at `motifs` and `inventory_deltas` | Medium | Must have |
| **Known Wallet Monitoring** | Watch foundation/treasury wallets | Filter txs where `attribution` or `inventory_deltas.subject` matches known addresses | Low | Must have |
| **Intent-based Filtering** | Only care about certain transaction types (e.g. Swaps, Liquidity) | Use `classification.intent_kind` | Very Low | High |
| **Weekly Summary Report** | Generate a human-readable report | Aggregate multiple `TxReport` outputs over 7 days | Medium | Must have |
| **Basic Suspicious Activity Score** | Give UNI a simple "risk score" for the day | Combine signals from `economics`, `motifs`, and volume patterns | Medium | Should have |

---

### Detailed Technical Explanation

#### Feature 1: UNI Transaction Ingestion (Foundation)

**How it works technically:**

- You need a way to discover new transactions that involve the UNI token contract.
- Options:
  - Poll new blocks and filter logs/transfers for the UNI contract address.
  - Or use a service that streams ERC-20 `Transfer` events for UNI.
- For every relevant tx hash → call your own API:

```json
POST /analyze
{
  "chain": "ethereum",
  "tx_hash": "0x..."
}
```

- Store the full `TxReport` (or selected fields) in a database.

**Key fields you will use from `TxReport`:**
- `tx.hash`, `tx.block_number`
- `classification.intent_kind`
- `inventory_deltas[]` (especially where `asset_label` = "UNI")
- `economics.net_usd_before_gas`
- `attribution`

#### Feature 2: Large Transfer / Outflow Alerts (Easiest High-Value Feature)

**How it works:**

After getting the `TxReport`, check these conditions:

```python
if "UNI" in any delta.asset_label for delta in report.inventory_deltas:
    if delta.direction == "Outflow" and delta.usd.available:
        if delta.usd.value > 100_000:          # e.g. > $100k
            trigger_alert(...)
```

Also check:
- `economics.net_usd_before_gas` is largely negative
- `attribution.operating_subject` is a watched wallet

This gives you **real-time alerts** when big UNI moves happen from important wallets.

#### Feature 3: Basic Wash / Circular Trade Detection

**How it works:**

This requires looking at **multiple transactions** together (your current engine is single-tx, so you add a thin layer on top).

Steps:
1. Store recent `TxReport`s in a time window (last 30–60 mins).
2. Look for patterns across reports:
   - Same wallets appearing in `inventory_deltas` in opposite directions quickly.
   - Multiple `motifs` of type `ProtocolSwap` or `ClosedValueFlow` between the same set of addresses.
   - High volume with low net change in holdings.

You can start with simple heuristics (no ML needed in MVP).

#### Feature 4: Known Wallet Monitoring

**How it works:**

- Maintain a simple list/database of important addresses (Uniswap foundation, treasury, known large holders, suspected MM wallets).
- When processing a `TxReport`, check if any address in:
  - `attribution.tx_signer`
  - `attribution.operating_subject`
  - `inventory_deltas[].subject`
  appears in your watchlist.

If yes → apply special rules or higher priority in alerts/reports.

#### Feature 5: Intent-based Filtering & Classification

This is where your engine shines.

You can ignore most transactions and only deeply process interesting ones:

```python
interesting_intents = [
    "Swap", "AggregatedSwap", "LiquidityProvision", 
    "LiquidityRemoval", "TreasurySweep", "Arbitrage"
]

if report.classification.intent_kind in interesting_intents:
    process_further(...)
```

This dramatically reduces noise.

#### Feature 6: Weekly Summary Report

**How it works:**

At the end of every week:
- Query all stored `TxReport`s for UNI in the last 7 days.
- Aggregate:
  - Total volume analyzed
  - Number of large outflows
  - Most common `intent_kind`
  - Number of alerts triggered
  - Notable motifs or warnings
- Generate a clean Markdown or PDF report.

You can start by manually reviewing the data and later automate it.

---

### What You Still Need to Build (On Top of Current Engine)

Your current engine gives you **per-transaction intelligence**. For monitoring you need these additional layers:

| Layer                    | What It Does                          | Status          | Effort |
|--------------------------|---------------------------------------|-----------------|--------|
| Transaction Discovery    | Find UNI-related txs in new blocks    | Need to build   | Medium |
| Storage                  | Save `TxReport` data over time        | Need to build   | Medium |
| Rules & Alerting Engine  | Apply logic on top of reports         | Need to build   | Medium |
| Dashboard + Reports      | Show data to Uniswap team             | Need to build   | High   |
| Known Wallet Management  | CRUD for watchlist addresses          | Need to build   | Low    |
| History / Time Window    | Look across multiple txs              | Need to build   | Medium |

---

### Recommended MVP Feature Set (Realistic)

For the first pilot with Uniswap, build only these:

1. **UNI Transaction Ingestion** (via block polling or event streaming)
2. **Large Transfer Alerts** (using `inventory_deltas` + thresholds)
3. **Known Wallet Monitoring**
4. **Basic Weekly Summary Report** (manual or semi-automated at first)
5. **Simple Slack Alerts**

This combination already gives them **independent visibility** they don’t have today.

---

**Would you like me to give you:**

- A technical architecture diagram (text version) for this MVP?
- Sample code structure (how to poll blocks + call your API + store reports)?
- Exact rules you can implement first for alerts?

Just say which one you want.