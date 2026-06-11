# Paralens: Product Diagnosis

You built a serious semantic reasoning engine and are trying to sell an accounting product you have not built. That mismatch is the source of the frustration.

---

## 1. What the architecture actually is

Paralens is a **deterministic, layered transaction semantics pipeline**:

| Layer | What it does |
|-------|-------------|
| **L0** | Trace reconstruction → canonical economic movements |
| **L1** | Evidence bundle (movements, frames, logs) |
| **L2** | TVFG — token-value flow graph with lane conservation |
| **L3** | Scope tree, structural primitives, actor attribution context |
| **L4** | Motifs (exchange legs, transfers, approvals, lending, etc.) |
| **L5** | Intent grammar — 30+ labels (`Swap`, `AggregatedSwap`, `BridgeDeposit`, `Liquidation`, etc.) |
| **L6** | **Transaction-local** economics: inventory deltas, gas costs, partial USD, structural profit |
| **position_accounting** | Explicitly **future** — trait stubs only, no implementation |

The orchestration boundary is clean (`analyze_transaction` in `analysis.rs`). Binaries wire RPC, registry, and display. The engine itself is well-factored.

**Critical architectural decision you already made:** L6 deliberately refuses multi-transaction realized/unrealized PnL. Your own code says this belongs in `position_accounting`, which does not exist.

---

## 2. What the system does today (product lens)

**For a single Ethereum mainnet transaction**, given trace RPC access:

1. Reconstructs all value movements from execution traces (not just ERC-20 Transfer logs).
2. Builds a flow graph and detects structural patterns (multi-hop routes, exchange legs, approvals).
3. Assigns a **transaction-level intent label** with confidence (`Proven` / `PartiallyProven` / etc.).
4. Computes **per-transaction** token deltas for an elected actor, with partial USD valuation via Uniswap pools + Chainlink.
5. Surfaces flags: unpriced assets, reverts, actor ≠ signer.

**For a wallet**, `fetch_wallet`:
- Streams tx history via HyperSync
- Classifies up to 1,000 recent txs through the full pipeline
- Shows results in a **Ratatui TUI** or terminal table
- Produces `WalletClassifyRowV2` — a serde struct that is *almost* a product schema

**What it does NOT do:**
- Produce a customer-ready artifact (report, API, dashboard)
- Multi-transaction cost basis or portfolio PnL
- Reliably attribute economics to the right party on aggregator routes
- Price long-tail ERC-20s
- Run as a hosted service

The `paralens` CLI dumps L0–L6 internals. Your `docs/v4/dbg/transactions/` files show that **hand-written AI summaries** are 10× more useful than the CLI output. You already know what good looks like — you just have not productized it.

---

## 3. Leverage vs. distractions

### Leverage (protect and ship)

- **L0–L2 trace reconstruction** — This is the moat. Most indexers give you logs; you rebuild execution semantics. Hard to replicate.
- **L5 intent taxonomy + grammar** — This is the product surface. "What happened?" is the question customers pay to answer.
- **Structural classification without full registry** — Registry enriches; it is not required. Smart design for coverage.
- **`fetch_wallet` + datastore caching** — Operational workflow for batch analysis. Design partners need this.
- **`WalletClassifyRowV2` / `TxEconomicSummary`** — Your product data model already exists in `presentation/economic.rs`.
- **1,600-line Ethereum registry** — Enough for Uniswap, Aave, 1inch, major bridges on mainnet.

### Distractions (stop or defer)

- **`position_accounting` module** — Interfaces with no implementation. Building PnL here is a new product.
- **Perfect ERC-20 pricing** — Uniswap V2/V3 discovery for every token is a pricing company, not V1.
- **Registry expansion** (Ekubo, Fusion RFQ, every new protocol) — Chasing completeness before you have a paying customer.
- **L4/L5 edge-case perfection** — MEV bot vs. user swap vs. limit-order fill is academically interesting; not V1-blocking.
- **`paralens` CLI layer dumps** — Engineering debug tool, not product.
- **AI narrative summaries in docs** — Valuable later; you are manually doing what the product should automate structurally.
- **Multi-chain** — Ethereum mainnet only until someone pays.
- **Ratatui TUI as the product** — Fine for you; unusable for a customer.
- **Cosmetic tags / profile module** — Dead weight.

---

## 4. Are you prematurely optimizing?

| Concern | Verdict |
|---------|---------|
| **Perfect PnL** | **Yes — wrong layer entirely.** Architecture defers this. Building it now is building a second product on an unfinished foundation. |
| **Complete token pricing** | **Yes for V1.** Price ETH, WETH, USDC, USDT, DAI, WBTC, and ~15 blue chips. Flag everything else `unpriced`. Customers accept partial valuation with clear flags. |
| **Edge-case correctness** (MEV bots, limit-order fills, Ekubo) | **Mostly yes.** Fix the top 3 patterns that break *user-initiated* txs. Do not chase forensic perfection. |
| **Actor attribution on aggregator routes** | **No — this is V1-critical.** Your own debug doc on `0x207...` shows a $469 user swap attributed to a 1inch execution contract with `$-328` "PnL." That destroys trust on the most common DeFi tx type. |
| **Intent label precision** (AggregatedSwap vs. MEV resolver) | **Yes for V1.** Directionally correct category is enough if actor and token flows are right. |

**The trap:** You are grading yourself on accounting software criteria (PnL, pricing coverage) when the engine's natural wedge is **semantic classification** — something Etherscan, Dune, and raw indexers do not provide.

---

## 5. ONE narrow use case

**Automated Wallet Activity Ledger for crypto treasury and operations teams.**

> "Classify every transaction across our Ethereum wallets into a human-readable activity ledger we can hand to auditors, compliance, or our CPA — without an analyst spending days in Etherscan."

Not tax filing. Not portfolio tracking. Not MEV analytics. **Replace manual transaction labeling.**

---

## 6. First customer profile

**Head of Operations or Finance at a crypto-native trading firm, market maker, or DeFi protocol treasury team (10–80 people).**

**Profile:**
- Manages 3–20 Ethereum wallets (treasury, operational, deployment)
- Currently: analyst exports Etherscan CSVs or uses Zerion/Koinly and manually relabels
- Pays for: RPC infra, HyperSync/Envio, maybe CoinTracker for personal tax
- Pain: Weekly/monthly "what did we do on-chain?" takes 15–25 hours of skilled analyst time
- Budget authority: $1,500–5,000/month for tools that save headcount

**Why they pay:**
- Analyst time at $100–200/hr effective cost → $2,000–5,000/month saved
- Auditors and LPs ask "classify this wallet's activity" — they have no good answer today
- Block explorers show *transfers*; they need *intent* (swap vs. bridge vs. LP add vs. internal transfer)
- They do **not** need perfect cost basis for V1 — they need a classified ledger with confidence flags

**Who NOT to sell first:** Retail tax users (Koinly owns this), Chainalysis-style forensics (sales cycle too long), portfolio apps (will build in-house).

---

## 7. What V1 output should look like

Not L0–L6 dumps. Not a TUI. A **single deliverable per wallet**:

### A. Executive summary (1 page)

```
WALLET ACTIVITY REPORT
Wallet:     0x790F117A...42CFc88
Period:     Jan 1 – Mar 31, 2026
Chain:      Ethereum Mainnet
Txs:        847 analyzed | 771 classified (91%) | 76 flagged for review

ACTIVITY BREAKDOWN
─────────────────────────────────────────────
Category              Count    % of Total
─────────────────────────────────────────────
Swap / Trade            412      48.6%
Transfer (out)          143      16.9%
Transfer (in)            87      10.3%
LP Add/Remove            64       7.6%
Bridge                    31       3.7%
Approval only             18       2.1%
Contract interaction      12       1.4%
Unclassified              76       9.0%
─────────────────────────────────────────────

ESTIMATED FLOW (priced transactions only)
  Total in:   $2,847,300
  Total out:  $2,801,150
  Net:         +$46,150
  Gas paid:       $3,420
  ⚠ 142 transactions contain unpriced tokens — see detail rows

FLAGS REQUIRING REVIEW: 23 txs (actor ≠ signer, partial pricing, unclassified)
```

### B. Transaction detail (CSV — the actual product)

```csv
date,block,tx_hash,category,subcategory,confidence,signer,actor,token_in,amount_in,token_out,amount_out,net_usd,gas_usd,priced_coverage,flags,etherscan_url
2026-03-15,25263395,0x2072...,Swap,Aggregated Swap,Medium,0x790F...,0x790F...,469.48 USDC,,469.71 USDT,,+0.23,0.06,2/2,ok,https://etherscan.io/tx/0x2072...
2026-03-14,25258379,0xdd9e...,Swap,MEV/Resolver,High,0x8d7b...,0x6745...,172.15 USDC,,143.07 CVX,,+0.37,0.23,1/2,unpriced,https://etherscan.io/tx/0xdd9e...
2026-03-10,25110200,0xabc1...,Transfer,Simple Transfer,Proven,0x790F...,0x790F...,,50.0 ETH,,,-$82000,0.12,1/1,ok,...
```

### C. Review queue (the honesty layer)

A separate section listing txs where the engine is uncertain — `UnknownComplexFlow`, `actor ≠ signer`, `unpriced > 0`, `PartiallyProven`. This builds trust. Perfect coverage is not required; **visible uncertainty** is.

**What you already have:** 80% of the CSV columns exist in `WalletClassifyRowV2`. **What is missing:** token in/out columns, human-readable labels, date, assembled export, actor fix for router txs, HTML wrapper.

---

## 8. Prioritized roadmap

### Must finish before first customer

1. **`wallet_report` command** — `fetch_wallet` → CSV + HTML summary (no TUI). One command, one artifact.
2. **Actor fix for infrastructure-router txs** — When `tx.to` is a registered router/aggregator, actor = `tx.from`. Your L3 code intends this; the 1inch execution-contract bug must be fixed and golden-tested.
3. **Token in/out columns** — Extract from L6 inventory deltas for the elected actor. Customers need "what moved," not just net USD.
4. **Human-readable labels** — `AggregatedSwap` → "Swap (via aggregator)". Map all 30 intents.
5. **Run on 3 real customer wallets** — Measure classification rate. If < 85% on their cohort, fix top failure modes only.
6. **Design partner** — One firm, one wallet set, weekly iteration. Do not build in isolation.

### Nice to have (after first paying customer)

- Top-50 token pricing expansion (BBTC, CVX, major DeFi governance tokens)
- JSON API endpoint (single wallet, single report)
- Block timestamp in output
- Counterparty column (who received/sent)
- Email/Slack digest on schedule

### Ignore until product-market fit

- Multi-transaction PnL / cost basis / `position_accounting`
- Multi-chain
- Full ERC-20 pricing coverage
- Registry entries for Ekubo, Fusion RFQ, every new protocol
- AI narrative summaries
- Web dashboard
- Reorg handling
- MEV bot vs. resolver intent disambiguation
- Perfect gas attribution to actor

---

## 9. Biggest risks

### Product risks

| Risk | Severity | Mitigation |
|------|----------|------------|
| **Building accounting when customers need classification** | Critical | Sell the ledger, not PnL. Let CPAs do cost basis. |
| **No design partner** | Critical | Find one ops lead at a trading firm this week. Offer free pilot. |
| **"Technically impressive" ≠ trustworthy** | High | Actor bug on aggregator swaps kills credibility on demo #1. Fix before any customer call. |
| **Trace RPC cost/latency at scale** | Medium | Datastore caching helps. Price per-wallet, not per-tx, in early contracts. |

### Technical risks

| Risk | Severity | Notes |
|------|----------|-------|
| **Actor election on aggregator/intermediary txs** | High | Documented failure in your own debug files. |
| **Classification coverage on non-DeFi wallets** | Medium | NFT, governance, custom contracts → `UnknownComplexFlow`. Acceptable with review queue. |
| **Pricing gaps on customer's specific tokens** | Medium | Flags, not silence. Never show a dollar number without priced_coverage. |
| **Trace RPC dependency** | Medium | Chainnodes/QuickNode single point of failure. Cache aggressively. |

---

## 10. If I were founder with 30 days

I would not touch PnL, pricing coverage, or registry expansion. I would ship one report one customer would pay for.

### Week 1: Customer + measurement (Days 1–7)

| Day | Focus |
|-----|-------|
| 1 | Identify 10 target ops/finance leads at crypto trading firms and DeFi treasuries. Cold outreach: "I'll classify your last 500 txs free." |
| 2 | Pick design partner from responses. Get 2–3 wallet addresses. |
| 3 | Run `fetch_wallet` on their wallets. Measure: % classified, top failure modes, actor errors. |
| 4 | Fix actor election for router/aggregator user swaps. Add golden test from `0x207...` case. |
| 5 | Add token in/out to `WalletClassifyRowV2` from L6 deltas. |
| 6 | Human-readable intent label mapping (30 entries). |
| 7 | Review design partner results. Present gaps honestly. |

### Week 2: The artifact (Days 8–14)

| Day | Focus |
|-----|-------|
| 8–9 | Build `wallet_report` binary: CSV export + HTML summary template. |
| 10 | Add block timestamp, Etherscan links, review-queue section. |
| 11 | Run report on design partner wallets. Send them the CSV. |
| 12 | 30-min call: "What's wrong? What's missing? Would you pay?" |
| 13 | Fix top 3 issues from call (likely: token names, date, one classification gap). |
| 14 | Second report iteration. |

### Week 3: Pricing + packaging (Days 15–21)

| Day | Focus |
|-----|-------|
| 15 | Price top 20 tokens beyond current set (BBTC, CVX, LINK, UNI, AAVE). Hardcode or registry — don't build a pricing engine. |
| 16 | Add `priced_coverage` column everywhere USD appears. Never show silent partial numbers. |
| 17 | Write 1-page pricing: $2,000/month per 5 wallets, weekly report. |
| 18 | Send proposal to design partner. |
| 19–21 | Negotiate. If yes → invoice. If no → second design partner from Week 1 list. |

### Week 4: Close or pivot (Days 22–30)

| Day | Focus |
|-----|-------|
| 22–24 | If paying: onboard, run first production report, collect testimonial. |
| 22–24 | If not paying: diagnose objection. Wrong customer? Wrong output? Wrong wedge? |
| 25–27 | Minimal hosted delivery (even: "email us wallets, we send CSV Friday"). No API yet. |
| 28–30 | Document V1 scope. Write post-mortem: what worked, what to cut. |

**Daily rule:** No layer pipeline work unless it directly improves the CSV a customer will open in Excel.

---

## The brutally honest answer

You are building the **wrong product on top of the right engine**.

The engine answers: *"What happened in this transaction, structurally?"*
You are trying to ship: *"What is my cost basis and PnL?"*

Those are different companies. The first is a **semantic classification layer** with a 6–12 month path to revenue. The second is a **crypto accounting platform** requiring multi-year investment, regulatory positioning, and competing with Koinly, CoinTracker, and specialized CPAs.

Your debug docs prove the engine can produce insight a human finds valuable. But you are presenting `tvfg_edges=10` to a world that wants a CSV they can filter in Excel.

**Stop building capabilities. Start building the last mile.**

---

## Summary

| | |
|---|---|
| **One-sentence product** | Paralens turns raw Ethereum wallet history into a classified, auditor-ready activity ledger with confidence flags. |
| **Single target customer** | Head of Ops/Finance at a crypto trading firm or DeFi treasury team (10–80 people, 3–20 wallets). |
| **Single use case** | Replace manual Etherscan transaction labeling with an automated weekly activity report. |
| **Exact V1 scope** | Ethereum mainnet. One wallet batch (≤1,000 txs). CSV + HTML report with intent, token flows, partial USD, flags, review queue. Actor fix for router txs. Top-20 token pricing. |
| **Features to cut** | Multi-tx PnL, cost basis, `position_accounting`, multi-chain, long-tail pricing, registry expansion, AI summaries, TUI, L0–L6 CLI dumps, MEV intent disambiguation. |
| **30-day milestones** | **Day 7:** Design partner wallets measured + actor fix. **Day 14:** First report delivered. **Day 21:** Pricing proposal sent. **Day 30:** First paying customer or documented pivot. |

The shortest path to revenue is not making the engine more correct. It is making `WalletClassifyRowV2` something a human opens on Monday morning and trusts enough to expense.