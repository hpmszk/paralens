# Tripwire — Project Documentation

*Real-time onchain loss prevention, built on the transaction classification engine.*

**Status:** v0 product spec / strategy
**Codename:** Tripwire (product) · ParaLens (platform/company) — names are placeholders, swap freely
**Owner:** You
**One-line bet:** *We turn your single-transaction intelligence engine into a real-time guardian that explains and risk-scores every transaction touching the wallets, contracts, and counterparties an org cares about — and screams (or blocks) the instant money is in danger.*

---

## 0. TL;DR — the bet in five lines

1. The asset isn't "UNI monitoring." The asset is an engine that turns **one raw transaction into structured economic meaning in real time.** Choose the business that monetizes *that*.
2. The strongest, fastest-paying use of that engine is **loss prevention**, not market-integrity reporting. Painkiller, not vitamin.
3. The niche: **crypto-native orgs that hold or move serious money onchain** (funds, trading desks, protocol foundations, treasuries, large family offices) — bought by a named person with a budget, not a governance vote.
4. The killer feature is **verdict-before-signing**: point the engine at a *pending* transaction and say "sign / don't sign, here's exactly why." That's your engine aimed one block earlier.
5. Pricing follows value: you protect 8–9 figures, you charge **$2k–$15k+/month**, and customers renew forever because cancelling = going blind. That's the money machine.

---

## 1. What we actually own (the real asset)

The engine exposes `POST /analyze` → `TxReport`. Given a chain + tx hash on Ethereum mainnet, it returns rich structured intelligence:

| Field | What it gives us | Why it's valuable |
|---|---|---|
| `classification.intent_kind` | What the tx *was* (Swap, LiquidityProvision, TreasurySweep, Arbitrage, …) | Lets us filter noise and react to *meaning*, not raw transfers |
| `inventory_deltas[]` | Per-subject asset movements: direction (in/out), amount, asset label, USD value | The core of "what moved, to whom, how much" |
| `economics.net_usd_before_gas` | Net economic effect of the tx | "Did this wallet just lose money?" in one number |
| `attribution` | `tx_signer`, `operating_subject` | "Who initiated / who is the principal" |
| `motifs` | Behavioral shapes: `ProtocolSwap`, `ClosedValueFlow`, … | Pattern primitives for detecting abnormal/suspicious flows |

**Translate that into one sentence the market understands:**
> Most tools tell you a transaction *happened*. We tell you what it *means* — instantly, in dollars, with who and why.

That single capability is the whole product. Every feature below is just "where do we point it" and "what do we do with the answer."

**Current honest constraints (design around these, don't hide them):**
- Ethereum mainnet only.
- Single-transaction (the engine analyzes one tx at a time; cross-tx logic is a layer *we* build on top).
- Reacts to confirmed transactions (pending/pre-execution analysis is an addition — and it's the most valuable one, see §6).

---

## 2. Honest validation of the original plan

The file in front of me argues for: *independent onchain monitoring of UNI for Uniswap DAO — wash-trade detection, large-transfer alerts, weekly integrity reports, $4k pilot.*

**Steelman (what's right about it):**
- The features are genuinely buildable on the current engine. ✅
- "Independent visibility the MM reports don't give you" is a real, true insight. ✅
- Narrowing to one token to ship in weeks is the correct instinct. ✅

**Where it quietly kills the business:**

| Problem | Why it matters |
|---|---|
| **DAO as first buyer** | No budget owner, no single signer, payment via multisig, decisions by forum + governance. A $4k invoice can take a quarter. This is the hardest B2B motion in crypto. |
| **The value is a *vitamin*** | "Market-integrity reports" compete with Nansen, Arkham, Dune, Allium, Chainalysis, and the MM's own dashboards. "Nice to know" gets cut first, renews worst. |
| **Incomplete signal by design** | UNI's real trading is mostly on CEXes and increasingly L2s. Mainnet ERC-20 transfers are a slice of the truth. A sophisticated DAO will know the picture is partial — which undercuts the pitch. |
| **Weak ROI story** | "We found some suspicious wash volume" doesn't map to dollars saved. Hard to renew on. |

**The verdict:** *Right capability, wrong first buyer and wrong job.* You built a seatbelt and the plan is to sell it as a dashcam to a committee.

**The fix (keep ~90% of the features, re-point them):**

| Original framing (vitamin) | Reframed (painkiller) |
|---|---|
| "Abnormal selling from a watched wallet" | "Money is leaving your treasury right now — here's what" |
| "Independent visibility into UNI flows" | "Independent visibility into **your** wallets and **your** counterparties" |
| "Weekly integrity report for governance" | "Real-time alert + a clean audit trail your finance/security lead actually needs" |
| "Detect wash trading" | "Detect drains, malicious approvals, and abnormal value leaving wallets you own" |

Same engine. Same detection primitives. Buyer changes from *a committee policing someone else's token* to *a named operator protecting their own money.* That's the entire game.

---

## 3. The niche (start brutally narrow)

**Beachhead ICP — "crypto-native orgs with real money onchain and no real-time eyes on it":**

1. **Crypto funds & trading desks** (8–9 figures onchain, multiple hot wallets + multisigs). Buyer: COO / Head of Ops / Head of Security. Buys in days, not quarters. Pays for protection *and* edge.
2. **Protocol foundations / treasuries** (the *team* behind a DAO, not the DAO itself — there's almost always a foundation entity with a card and a bank account). Buyer: Foundation ops lead / Head of Treasury.
3. **Crypto-heavy family offices / large individual treasuries.** Buyer: the principal or their ops person.

**Why these and not DAOs first:**
- Single named buyer with authority and budget.
- Acute, dollarized pain ("I cannot afford to lose this").
- They hold value on **Ethereum mainnet** — your exact constraint becomes a non-issue (treasuries and multisigs live on mainnet).
- Fast contracts, fast renewals, expansion revenue (more wallets, more seats, more chains later).

**Where they hang out:** ops/security Telegram and Slack groups, MetaMask Institutional / Safe ecosystem, fund-ops communities, security researcher circles, Safe{Wallet} integrators. You sell person-to-person, not via a forum post.

> The DAO/token-integrity play is **not abandoned** — it becomes an *expansion module* (§11) sold to the same foundations, framed as "protect the treasury" first and "watch the token" second.

---

## 4. The product — Tripwire

**Core promise:**
> Tripwire watches every transaction touching the wallets, contracts, and counterparties you care about. The instant something economically dangerous happens — a drain, a malicious approval, value leaving, a risky counterparty — you know what it is, in plain English and in dollars, before the damage compounds. And before you ever sign, Tripwire tells you whether to.

**The "aha" moment (engineer this into the first 10 minutes):**
The user pastes in their Safe / treasury address. Within seconds Tripwire replays recent activity and renders it as *plain-English, dollar-denominated, risk-scored* history — "On May 3 this wallet approved unlimited USDC to an unverified contract" — something their current tools never made legible. They immediately see one thing they didn't know. That's the conversion.

**Two modes, one engine:**
- **Sentry (reactive):** real-time monitoring + alerting + audit trail on confirmed transactions.
- **Gatekeeper (proactive):** verdict-before-signing on pending transactions. *(The premium tier and the real moat — §6.)*

---

## 5. Feature set

Organized as **(A) the wedge you build now**, **(B) the features they pay more for**, **(C) expansion**. Every feature is mapped to the engine fields it stands on, so nothing here is hand-wavy.

### A. The wedge (build first, makes it useful day one)

| # | Feature | What it does | Engine fields used |
|---|---|---|---|
| A1 | **Watchlist** | Add the wallets/contracts you own or care about | (config layer) |
| A2 | **Plain-English live feed** | Every relevant tx rendered as a human sentence + USD | `intent_kind`, `inventory_deltas`, `economics` |
| A3 | **Large-outflow / value-loss alerts** | Fire when net value leaves a watched wallet over a threshold | `inventory_deltas.direction=Outflow`, `economics.net_usd_before_gas` |
| A4 | **Counterparty surfacing** | Show who the wallet just interacted with | `attribution`, `inventory_deltas.subject` |
| A5 | **Intent filtering** | Only react to meaningful intents; mute noise | `intent_kind` |
| A6 | **Alert delivery** | Slack + Telegram + email, with severity | (alerting layer) |
| A7 | **Audit trail / history** | Searchable, exportable record of what happened and what it meant | stored `TxReport`s |

> A1–A7 already beat what most of these orgs have today, which is "a block explorer and vibes."

### B. The features they pay *more* for (the money)

| # | Feature | Why it unlocks budget | Engine leverage |
|---|---|---|---|
| **B1** | **Verdict-before-signing (Gatekeeper)** | "Don't sign this, it drains you" prevents the loss instead of reporting it. This is the seatbelt. | Engine pointed at a *pending/simulated* tx (§6) |
| B2 | **Drain / exploit detection** | Detect the shape of a treasury drain or contract exploit in real time and escalate hard | `motifs`, `inventory_deltas`, `net_usd` collapse |
| B3 | **Approval & allowance monitoring** | Most thefts ride on a malicious `approve`. Flag unlimited/odd approvals to unverified spenders | `intent_kind=Approval`, counterparty attribution |
| B4 | **Counterparty risk scoring** | Score the *other side*: fresh wallet, mixer-adjacent, sanctioned, known-bad, high-churn | counterparty history + labels layer |
| B5 | **Circular / wash / round-trip detection** | The original feature, kept — useful for funds policing their own desk and for fraud signals | cross-tx `motifs`, opposing `inventory_deltas` |
| B6 | **Suspicious Activity Score (per wallet/day)** | One number ops can watch; trips workflows | composite of `economics` + `motifs` + volume |
| B7 | **Audit-ready reports** | Finance/auditors need "what happened and what it meant" in dollars. You already produce the semantics | aggregated `TxReport`s → PDF/CSV |
| B8 | **Webhooks / response hooks** | Don't just alert — trigger their playbook (page on-call, pause a bot, co-sign freeze) | alerting layer + API |

### C. Expansion (later, raises ACV and TAM)

- **More chains / L2s** (Arbitrum, Optimism, Base) — directly addresses your biggest constraint and unlocks the buyers the original file had to cut.
- **Multi-wallet / multi-entity** dashboards, roles & seats.
- **Token-integrity module** (the UNI play) sold to foundations.
- **Public enrichment API** ("explain this tx" / "score this tx") sold to wallets, accounting tools, and other builders — turns the engine itself into a product.
- **Insurance / underwriting data** partnerships (your loss-prevention signal is exactly what onchain insurers want).

---

## 6. The killer feature, in detail — Verdict-before-signing (Gatekeeper)

**Why this is the whole moat.** Monitoring tells you about a loss *after* it happens. A treasury/multisig signs deliberately — there is a window between "transaction proposed" and "transaction signed/executed." Your single-transaction engine is *perfectly* shaped to fill that window: it already turns one transaction into "what will move, to whom, in dollars, with what intent." Run it on the *pending* transaction and you get a verdict.

**Flow:**
1. A signer is about to approve a Safe transaction (or a bot is about to fire one).
2. Tripwire receives the unsigned/pending tx (Safe Transaction Service hook, or paste, or RPC pending feed).
3. It simulates execution against current state and runs the result through `/analyze`.
4. It returns a **verdict card**:
   - *What this will do:* "Sends 412,000 USDC out; receives nothing back."
   - *Counterparty:* "0xabc… — created 2 days ago, no prior history, unverified contract."
   - *Risk:* **BLOCK** — "Net outflow with no return value to an unknown new contract. This matches a drain pattern."
   - *Recommendation:* sign / caution / don't sign.

**Why it monetizes hard:**
- It's the difference between selling a *report* and selling a *seatbelt*. Buyers will pay 5–10x for prevention over notification.
- It's sticky to the point of being un-cancellable: once signers rely on the verdict step, removing it feels like removing the brakes.
- It's *exactly your engine*, one block earlier. The hard part (semantic understanding of a tx) you already solved. The addition is pending-state simulation, which the user explicitly told me not to discount on difficulty.

> Build the wedge (§5A) to get in the door cheaply and fast. Build Gatekeeper to become irreplaceable and expensive.

---

## 7. How it works (architecture)

You have per-transaction intelligence. A monitoring/prevention product needs five layers on top. None are exotic.

```
                 ┌──────────────────────────────────────────────┐
                 │                  TRIPWIRE                      │
                 │                                                │
 Ethereum    ┌──▶│ 1. INGESTION   discover relevant txs           │
 mainnet     │   │    - watched-address & token log filters       │
 (blocks,    │   │    - pending feed (Safe svc / mempool) ──┐     │
 mempool,    │   │                                           │     │
 Safe svc)   │   │ 2. CLASSIFY    call POST /analyze ◀────────┘     │
             │   │    - confirmed tx → TxReport                    │
             │   │    - pending tx  → simulate → TxReport          │
             │   │                                                │
             │   │ 3. STATE       store TxReports + wallet history │
             │   │    - per-wallet 30–90d rolling history          │
             │   │    - counterparty labels & risk cache           │
             │   │                                                │
             │   │ 4. RISK ENGINE rules + scoring on top           │
             │   │    - thresholds, approvals, drain patterns      │
             │   │    - cross-tx wash/circular detection           │
             │   │    - Suspicious Activity Score                  │
             │   │                                                │
             │   │ 5. DELIVERY    verdicts, alerts, dashboard, API │
             │   │    - Slack/Telegram/email/webhook               │
             │   │    - web dashboard + audit reports              │
                 └──────────────────────────────────────────────┘
```

**Layer notes:**

- **Ingestion.** For confirmed: subscribe to new blocks, filter logs/transfers for watched addresses and tracked tokens, push tx hashes to classify. For pending: integrate Safe Transaction Service (for multisig flows) and/or a mempool stream. *Cheap trick:* you don't need to analyze everything — filter to watched addresses first, then to interesting `intent_kind`s.
- **Classify.** Thin orchestration around your existing `/analyze`. Confirmed txs pass the hash; pending txs get simulated to a result, then analyzed. Persist the full `TxReport` (or the subset you need).
- **State.** A store of TxReports keyed by wallet + time, plus a counterparty table (address → labels, first-seen, risk score). This is what makes cross-tx detection and history/audit possible — the engine is stateless, Tripwire is not.
- **Risk engine.** Pure logic over stored reports. Start rules-based, no ML needed: thresholds, "approval to unverified spender," "net outflow with no return," "A→B→A within N blocks," etc. The Suspicious Activity Score is a weighted composite you can tune.
- **Delivery.** Verdict cards (Gatekeeper), severity-ranked alerts (Sentry), a clean governance-friendly dashboard, exportable audit reports, and webhooks so customers wire it into their own playbooks.

**Minimal data model (starter):**
```
Watchlist(id, owner_org, address, type[wallet|contract|counterparty], label, thresholds)
TxRecord(tx_hash, block, ts, watched_address, intent_kind, net_usd, deltas_json, attribution_json)
Counterparty(address, first_seen, labels[], risk_score, notes)
Alert(id, tx_hash, severity, rule_fired, status[open|ack|resolved], delivered_to[])
Verdict(pending_id, decision[sign|caution|block], reasons[], simulated_report_json)
```

---

## 8. Dashboard (keep it operator-grade, not trader-terminal)

1. **Overview** — money safe / at risk, open alerts, score per watched wallet.
2. **Live feed** — plain-English, dollarized stream of what's happening.
3. **Alerts** — severity-ranked, ack/resolve workflow, who's on it.
4. **Verdicts** — pending transactions awaiting a sign/don't-sign decision.
5. **Counterparties** — who you've been transacting with, and their risk.
6. **Watchlists** — manage addresses, thresholds, labels.
7. **Reports** — exportable audit trail for finance/auditors/governance.

Design principle: a non-engineer ops/finance person should understand every screen without knowing what a calldata is.

---

## 9. Monetization (how it becomes a money machine)

**Principle: price on value protected, not features shipped.** You're standing between an org and a catastrophic loss. That justifies real money.

| Tier | Who | Price (monthly) | Includes |
|---|---|---|---|
| **Sentry** | Funds/treasuries wanting eyes-on | **$1,500 – $3,000** | Watchlists, live feed, alerts, audit trail, Slack/TG |
| **Sentry+** | + counterparty risk & wash/circular | **$3,000 – $6,000** | Adds B3–B6, scoring, on-demand reports |
| **Gatekeeper** | Anyone who signs big txs | **$6,000 – $15,000+** | Verdict-before-signing, drain detection, webhooks/response hooks, priority support |
| **Enterprise / API** | Large funds, exchanges, builders | **Custom ($60k–$250k+/yr)** | Multi-entity, SSO/roles, SLA, enrichment API, dedicated detection tuning |

**Land-and-expand levers (this is the compounding part):**
- More wallets / entities under watch.
- More seats (ops, finance, security all want logins).
- Sentry → Gatekeeper upgrade (the big one).
- More chains (each L2 added = upsell + new logos previously un-sellable).
- API consumption (other builders paying per call to "explain/score a tx").

**Why it renews forever:** the day they cancel is the day they go blind and unprotected. Loss-prevention has negative churn once embedded — they add wallets faster than they leave.

**The wedge offer to land logos fast:** a **2-week paid "Treasury X-Ray"** ($2k–$4k). You point Tripwire at their wallets, replay 90 days, and hand them a report of everything dangerous/odd you found that they didn't know — malicious approvals still live, value leaks, risky counterparties. High hit-rate, immediate "holy shit," natural conversion into a monthly seat. (This is your old "paid pilot," but with a painkiller payload.)

---

## 10. Go-to-market

**Beachhead motion (first 5 logos):**
1. Make a target list of ~50 funds/desks/foundations you can reach a *named person* at.
2. Lead with the **Treasury X-Ray** offer — concrete, paid, low-commitment, high-shock.
3. Deliver findings live on a call. Let the findings sell. ("Here's an unlimited USDC approval to a contract that no longer has code.")
4. Convert to monthly Sentry; upsell Gatekeeper once they trust the verdicts.
5. Turn each customer into a reference + a case study ("Tripwire caught X before it cost us $Y").

**Content that compounds:** publish (anonymized, with permission) real drains/approvals/leaks you caught. Loss-prevention war stories are the best marketing in crypto security — they sell fear and proof at once.

**Positioning line:**
> "Independent, real-time intelligence on every transaction touching your money. We tell you what's happening, what it means in dollars, and whether to sign — before it costs you."

---

## 11. Roadmap (pointed at the better buyer)

| Phase | Timeline | Scope | Goal | Pricing |
|---|---|---|---|---|
| **MVP — Sentry** | 4–6 wks | Watchlists, plain-English feed, outflow/approval alerts, audit trail, Slack/TG | Land 3–5 paid X-Rays → monthly | X-Ray fee → Sentry sub |
| **v1 — Sentry+** | +6–8 wks | Counterparty risk, wash/circular, Suspicious Activity Score, reports, dashboard | Convert + expand seats/wallets | Monthly sub |
| **v2 — Gatekeeper** | +2–3 mo | Pending-tx simulation, verdict cards, drain detection, webhooks | Become irreplaceable, raise ACV | Premium tier |
| **v3 — Expand** | +3–6 mo | L2s (Arbitrum/OP/Base), multi-entity, token-integrity module, public API | New segments incl. the original DAO play | Tiered SaaS + API + enterprise |

> Note where the **original UNI/DAO plan lands**: v3, as a *module* sold to foundations you already serve — by then you have references, a real product, and an easier "protect-the-treasury-too" framing.

---

## 12. Moats, risks, and the competitive map

**Where you sit:**
- **Analytics** (Nansen, Arkham, Dune, Allium): explain the *past*, broad, not real-time prevention. You're real-time and verdict-driven.
- **Security monitoring** (Hypernative, Hexagate, Forta-style): closest neighbors. They're strong on exploit detection; your edge is **economic-semantic clarity per transaction + the pre-signing verdict for treasuries/funds**, and you can win the *ops/finance* buyer who finds those tools too security-engineer-shaped.
- **Wallet-level tx security** (Blowfish/Wallet-Guard-style): consumer/wallet-embedded. You're the **org/treasury** version with audit trails and multisig workflow.
- **Compliance** (Chainalysis, TRM, Elliptic): AML/forensics, regulatory buyer. Adjacent, not your beachhead.

**Your defensible edge:** the semantic richness of the `TxReport` (you explain *meaning*, not just movement) + the verdict-before-signing workflow + an accumulating, labeled counterparty/wallet history that gets better the more you watch.

**Honest risks:**
- *Single-chain.* Mitigated by choosing buyers whose money lives on mainnet; de-risked fully in v3.
- *Detection quality.* Start rules-based and transparent; never overclaim. False positives erode trust fast in security — tune hard, let users mute, show your reasoning.
- *Pending-tx simulation is real engineering.* It's the moat *because* it's non-trivial; sequence it after the wedge funds you.
- *Incumbents.* Don't fight Hypernative on raw exploit-detection breadth. Win the *clarity + verdict + ops-buyer* niche first.

---

## 13. First 30 / 60 / 90 days

**Days 0–30 — make it useful:**
- Build ingestion (watched-address filtering) + classify orchestration over `/analyze` + state store.
- Plain-English feed, outflow + approval alerts, Slack/Telegram delivery.
- Ship the **Treasury X-Ray** as a service you can run manually if needed.
- Run 3 free X-Rays for design partners to prove the "holy shit" hit-rate.

**Days 30–60 — make it paid:**
- Counterparty surfacing + basic risk labels, wash/circular detection, Suspicious Activity Score.
- Minimal dashboard + exportable report.
- Convert design partners to paid Sentry. Sell 3–5 X-Rays.

**Days 60–90 — make it irreplaceable:**
- Prototype **Gatekeeper**: Safe pending-tx → simulate → verdict card.
- Land the first Gatekeeper upgrade.
- Publish your first (permissioned) "we caught X" case study.

---

## 14. Open questions for you (so I can sharpen this)

1. **What exactly does `/analyze` already detect well vs. poorly?** Your real detection ceiling decides how fast Gatekeeper and drain-detection are credible.
2. **Can the engine analyze a *simulated/pending* tx today, or only a confirmed hash?** This is the gating question for the whole premium tier.
3. **What's the full `intent_kind` taxonomy and `motifs` list?** I can map each to a specific rule/alert.
4. **Latency:** how fast is `/analyze` per tx? Real-time alerting and pre-sign verdicts have hard latency budgets.
5. **Do you have any warm intros** to a fund / desk / foundation ops person? The first logo decides the next ten.

---

*Bottom line: keep the engine, keep almost every feature in your original file, but stop selling reports to committees and start selling prevention to people with money and a budget. That's the move that turns this into a machine.*