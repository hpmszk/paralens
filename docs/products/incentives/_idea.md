I'll now stress-test this idea properly: real spend, what current filters miss, whether manufactured activity is actually detectable, and who would sign a contract. Starting with the market and the incumbents' methodologies.

Two strong signals: DefiLlama already manually excludes "deposits made purely for points farming", and Arbitrum's DRIP program is deploying up to 24M ARB of a $40M campaign specifically for borrow-side activity. Let me look at that live program's rules and anti-gaming provisions.

Research complete. Let me record the key refinements before writing up.

# Deep study: reward and payout integrity

**Verdict up front: the idea survives, but not in the form you stated it.** Three things have to change, and one of them is the whole framing.

1. Sell **weighting, not exclusion**.
2. Sell to the **payer**, never the growth team.
3. Judge **against each program's own rules**, never against a universal notion of "fake" — because Arbitrum's DRIP Season 1 literally paid people to loop.

---

## 1. The market is real, large, and recurring

| Fact | Source |
|---|---|
| ~$4.5B of airdrops distributed in 2025; ~11M participants; **median claim about $4.6k per eligible address** | [Dragonfly State of Airdrops](https://www.sec.gov/files/dragonflys-state-airdrops-report-2025.pdf) |
| LayerZero flagged **803,093 addresses (59%)**, with Chaos Labs and Nansen; self-reporters kept 15%, bounty hunters got 10% | [The Defiant](https://thedefiant.io/news/defi/layerzero-labs-identifies-800-000-potential-sybil-addresses-in-public-list) |
| zkSync flagged ~60%; Linea ~40% sybil; Optimism rejected 17,000 wallets worth **$18.6M** | [Streamflow](https://streamflow.finance/blog/sybil-attack-problem), [Nasdaq](https://www.nasdaq.com/articles/sybil-accounts-the-big-risk-new-airdrop-farmers-are-overlooking) |
| Still live in 2026: Monad (4.73B MON to 289k accounts), MegaETH TGE, OpenSea SEA, "[$5B airdrop season](https://bex.co/blog/2026/01/27/airdrop-season-2026-opensea-base-polymarket-hyperliquid-guide)" | multiple |
| Continuous programs: Merkl serves **1000+ companies incl. Circle, PayPal, Coinbase**; MetaMask pushed **$6M of LINEA** through it in Feb 2026; Aerodrome gas-rebate campaigns pay 200% cashback capped at $25/address | [Merkl](https://merkl.xyz/), [Merkl recaps](https://blog.merkl.xyz/monthly-recap-february-2026-private-campaigns-metamask-airdrop-and-more) |
| Arbitrum DRIP: **$40M program**, up to 24M ARB in Season 1, 12 epochs, ended Feb 2026 | [Arbitrum](https://blog.arbitrum.io/introducing-drip-the-defi-renaissance-incentive-program-on-arbitrum/) |
| Existing vendor spend for this exact judgment: Nansen **$150K+ per engagement**; Arbitrum paid OpenBlock **15,000 ARB** and Gauntlet **150,000 ARB**; Absinthe charges a monthly fee per campaign | [Coronium](https://www.coronium.io/blog/sybil-defense-multi-wallet-farming), [Arbitrum forum](https://forum.arbitrum.foundation/t/openblocks-stip-incentive-efficacy-analysis/23687) |

**Realistic ACV is $20–150K**, not $500K. At 10–30 engagements a year that's $0.5–3M ARR within two years. That is a real business and *not* venture-scale on its own — the expansion argument has to carry the rest.

---

## 2. The intellectual core: why this is defensible

Everyone else sells **identity** defense: funding-source clustering, timing correlation, IP correlation, device fingerprints (Trusta, Nansen, [Absinthe's SybilGuard with "30+ identity signals"](https://absinthe.network/enterprise)).

Identity defense is a **cheap arms race**. A wallet costs cents; proxies and anti-detect browsers are a commodity industry. And the farming meta has already adapted — the 2026 advice is literally "[deep, organic activity on a small number of wallets](https://streamflow.finance/blog/sybil-attack-problem)", which is designed to defeat clustering.

Economic-substance defense is an **expensive arms race for the attacker**. To fake economic substance you must take real capital risk: real exposure, real fees, real duration, real price risk. Either the farmer pays that cost — in which case the program got what it was buying — or their activity keeps a detectable signature: round trips, net-zero exposure, self-funded circularity, activity that only makes sense if the reward exists.

That asymmetry is the thesis. It's also why this doesn't get commoditized the way identity scores did.

**The crucial caveat that a naive version of this product gets wrong:** [DRIP Season 1 paid people to loop](https://blog.arbitrum.io/introducing-drip-the-defi-renaissance-incentive-program-on-arbitrum/) — "deposit syrupUSDC → borrow USDC → swap for more syrupUSDC → repeat". Looping there is the *product*, not the abuse. So substance is only meaningful **relative to the program's stated rules**. This is exactly the intent-to-effect conformance primitive, applied per program.

Third-party proof the judgment is needed and currently crude: **DefiLlama does it by hand.** Their methodology excludes recursive lending, excludes "deposits that take no real risk and serve no function other than inflating TVL — including deposits made purely for points farming", and removes incentive-farming volume "even when the trades are real", using blunt rules like minimum TVL-percentage tests on low-fee pools.

---

## 3. What is actually detectable, mapped to the engine

| Campaign type | Manufactured-activity signature | ParaLens today | To build |
|---|---|---|---|
| **Swap / volume** | Round-trip A→B→A, net exposure ≈ 0, cost = fees only | `ClosedCycle`, `RoundTripEnvelope`, `CyclicArbitrage` intra-tx | Cross-tx pairing over the epoch |
| | Trading against your own or a related LP position | Counterparty resolution to pool | LP position ownership + relatedness |
| | Volume routed via own contract / smart account to obscure identity | **Actor election (4337, Safe, relayers)** — a real edge | — |
| | Flash-funded volume | `FlashLoan` motif | — |
| **Liquidity / TVL** | Borrow-funded deposits (circular capital) | Morpho depth is strongest here | Cross-tx funding lineage |
| | Snapshot gaming: deposit before, withdraw after | `LiquidityAdd`/`Remove` motifs | Time-weighted position ledger |
| | Tick-gamed / JIT LP (passive LP returns eroded [up to 44% per trade](https://arxiv.org/abs/2509.16157)) | partial | V3/V4 tick range decoding |
| **Lending** | Self-borrow loops, collateral recycling, reward > interest carry | `Borrow`/`Repay`/`Supply`/`Withdraw` decoded | Net-exposure accounting per epoch |
| **Gas rebate** (Aerodrome-style) | Spam transactions with no economic effect to farm cashback | `GasAccounting` + `NonEconomic` intent | Per-address gas/economic-value ratio |
| **Bridging / quests** | Cross-chain round trips | — | Multi-chain (out of scope now) |

**Binding constraint: chain coverage.** Ethereum is strong, Base is thin (6-entry registry, the chain-1 hardcode in L3), and Arbitrum, Linea and MegaETH are effectively unsupported. So DRIP and the MetaMask/Linea campaign are **out of reach** until the registry expands. The addressable set today is Ethereum and Base campaigns: Morpho reward campaigns, Aerodrome, Uniswap, Euler, Merkl campaigns on Base.

---

## 4. The buyer problem — bigger than any technical risk

**Who actually wants this audit?** Not everyone at the customer.

| Party | Wants the truth? |
|---|---|
| Growth / BD lead running the campaign | **No.** Their KPI *is* the TVL and volume number. A report saying "40% of your volume is manufactured" attacks their own reporting. |
| Foundation / DAO / treasury funding the program | **Yes.** It's their money and their token emissions. |
| Distribution platform (Merkl, Absinthe, Streamflow) | **Yes**, reputationally — but they will want to build it, or bundle it cheaply. |
| Token holders, delegates, investors | Yes, but they don't sign contracts. |

This is the classic "who wants the audit" problem, and it dictates the go-to-market: **sell to the payer, through governance and foundation channels**, not to the growth team. The Arbitrum model — a public forum proposal, a program committee, a monitoring vendor — is the template, and it's a channel a solo founder can actually enter, because it's public.

**Second reframe: weight, don't exclude.** Programs have already moved this way — Espresso's Holder Score, Polymarket rewarding activity spread across markets rather than concentrated. Weighting is better for us too:
- No catastrophic false-positive event (an excluded real user is a public incident; a slightly down-weighted one is not).
- It avoids the [legal exposure around exclusions and appeal rights](https://www.thebulldog.law/airdrop-farming-and-sybil-accusations-legal-risks-for-users-and-protocols).
- It lets us sell a continuous score instead of a binary accusation.

---

## 5. Competition: honest read

| Who | What they sell | Where they stop |
|---|---|---|
| Nansen, Trusta | Identity clustering, sybil lists | Adapted farmers with clean funding and organic-looking behavior |
| Flipside | "Intelligence-driven growth" for airdrops, huge decoded datasets | SQL over decoded events: weak on new protocols, actor attribution, intra-tx structure |
| Chaos Labs, OpenBlock | Incentive efficacy and optimization for DAOs | Aggregate efficacy, not per-claimant evidence |
| Merkl, Absinthe, Streamflow | Distribution plus basic filters (Merkl auto-blacklists wash traders on CL campaigns) | Narrow, per-campaign-type heuristics |
| In-house data teams | Bespoke eligibility SQL, rebuilt every campaign | The repeated cost we remove |

No dedicated "reward integrity" company surfaced in searches. That's an opening **and** a warning: it may be a feature of distribution or data platforms rather than a standalone company. Plan for partnership or acquisition as a realistic outcome.

**Where we genuinely win:** brand-new protocols with no decoders (most campaigns!), smart-account and router-relayed activity, intra-transaction economic structure, and per-claim evidence that survives an appeal. **Where we lose:** breadth of chains, brand, and existing foundation relationships.

---

## 6. Where JEV fits, precisely

- **Rule compilation (its best use).** Every program's rules are different prose; DRIP's rules differ from a gas-rebate campaign's, which differ from a points season's. JEV maps rules to typed predicates via Choice over closed sets, with a human confirming. This kills the "rewrite eligibility SQL every campaign" cost.
- **Gray-zone weighting at population scale.** 10M wallets ≈ $1k per pass on JEV versus $25k+ on an LLM, with calibrated probabilities to set the review band.
- **Not** for arithmetic, thresholds, loop detection or any metric — all of that is code.

---

## 7. Benchmark: the ground truth is public

LayerZero published its flagged-address list on GitHub; Optimism and Linea published exclusion results. That gives supervised evaluation for free. But the number that sells is not precision against their lists — it's this:

> **Among wallets that passed the program's own filters and were paid, what share shows manufactured activity, and what was it worth in dollars?**

That is the entire pitch, the entire first experiment, and the entire kill criterion.

---

## 8. Go to market

1. **Retrospective leakage audit** as the wedge: a finished campaign, no integration, $10–25K fixed. Deliver a dollar figure plus per-wallet evidence.
2. **Public research as demand generation**: publish one rigorous analysis of a completed Ethereum or Base campaign. This is how OpenBlock and Chaos built DAO credibility. It is also politically spicy — expect the growth team named in it to be unhappy, which is precisely why you publish about a *completed* program.
3. **Forum procurement**: Arbitrum-style public proposals are an open door, pending chain support.
4. **Platform partnership** with Merkl or Absinthe as the integrity layer, once the retro audits prove the numbers.

Pricing: fixed-fee audits first. Contingency (3–10% of prevented leakage) only once you can measure the counterfactual cleanly — payout list before vs after, times token price.

---

## 9. Risks, ranked

1. **Buyer motivation conflict** (§4) — the top risk. Mitigation: sell to the payer; weight rather than exclude.
2. **Cyclicality.** 2026 commentary shows a shift toward "sustainable fee-based economics" and away from emissions. Mitigation: target continuous programs (Merkl, gas rebates, lending campaigns) over one-shot airdrops.
3. **Chain coverage** blocks the biggest current programs. Mitigation: Base first, since Base has both campaign volume and your Morpho depth.
4. **Adaptation** — farmers add real substance. This is a *win condition*, not a loss, but it compresses the measurable leakage over time.
5. **Feature-not-company**: Merkl or Flipside ships it. Mitigation: build the cross-program farm corpus fast; it's the only compounding asset here.
6. **False positives** creating public incidents. Mitigation: weighting plus a REVIEW band plus per-wallet evidence.

**Kill criteria:** on two completed campaigns, we cannot show material manufactured activity among *paid* wallets; or identity-clustering baselines capture nearly everything we find; or 0 of 10 program operators will buy a $15K retro audit after seeing their own numbers.

---

## 10. Next four weeks

- **Week 1:** Pick two completed Ethereum/Base campaigns (a Morpho reward campaign and a Merkl DEX or gas-rebate campaign). Campaign-scoped HyperSync ingestion. Classify every transaction, L0–L6.
- **Week 2:** Participant ledger (wallet × campaign × epoch): qualifying actions, economic size, position-time, funding lineage, net exposure. Substance detectors: round trips, circular funding, self-directed trades, gas-to-value ratio.
- **Week 3:** Rule compilation via JEV, plus the weighting model and evidence records. Base blockers fixed (the L3 chain-1 hardcode, registry).
- **Week 4:** Two leakage reports with dollar figures. Take them to 10 program operators and ask for $15K to do it on their next epoch.

Do not build: identity clustering, dashboards, multi-chain breadth, a self-serve product, or anything before the week-4 number exists.

---

## The honest bottom line

This is a **better business than the curator idea** (the buyer isn't the competitor, there are many buyers, and budgets are proven), and it's a **smaller business than it first appears** — $20–150K deals, cyclical, service-flavored at the start, in a market where Nansen and Flipside already have the relationships.

It's worth building because of one asymmetry: **identity defense gets cheaper to beat every year, and economic-substance defense gets more expensive to beat.** ParaLens is one of very few engines that can compute economic substance from execution traces rather than from decoded events, and JEV makes per-program rules cheap to apply at population scale.

The single experiment that decides it: take one finished campaign and measure how much of what was actually paid out went to manufactured activity. If that number is small, the business isn't there, and no amount of engineering fixes it.