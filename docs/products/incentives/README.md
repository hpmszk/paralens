# Incentives — the decision

**Final, 2026-09-22.** Engineering spec: [`system-design.md`](system-design.md).
Evidence annexes: [`incentive-integrity.md`](incentive-integrity.md) (market +
engine audit) · [`architecture.md`](architecture.md) (Merkl API + buyer sizing) ·
[`Idea.md`](Idea.md) / [`_idea.md`](_idea.md) (original).

---

## The one-paragraph answer

The incentive market is real, large and fully observable — **$255M/yr live,
~$451M distributed all-time, 80% of it Morpho + Aave, 57.5% on Ethereum and
Base** [measured]. But the product we specified — an incentive-efficiency index
sold to program sponsors — has a **buyer universe of 3–6 organizations** and
competes with analytics Merkl already sells. It is a strong research artifact
and a weak business. Reading Merkl's full documentation surfaced a second,
better-shaped opportunity in the same market: **$451M has been distributed on
the basis of an off-chain computation that nobody independently verifies**, and
Merkl's own verification infrastructure has been archived. That is a question
with regulated buyers and a shape that matches ParaLens. Its demand is
**unproven**. Both products share one first experiment, so run that before
choosing.

---

## Addendum 2026-09-23 — assurance is one application, not the definition

The verify experiment this document called for has since run: one Merkl campaign
(sky.money USDT Savings V2 on Morpho, Ethereum), **60 of 60 recipients
reconstructed independently, every divergence explained, 0 findings, in 3.5
minutes, with an identical `output_hash` across runs**
([`system-design.md`](system-design.md) §8.2). Independence is compiler-enforced:
a Merkl claim unlocks only with `ModeToken<Derive>`, which verify mode cannot
mint, so a Merkl claim physically cannot become a derivation input, and
`compile_fail` tests pin it (in `paralens-verify` for the mechanism, in
`paralens-incentives` for Merkl).

That answers feasibility — with three limits worth stating before any buyer
conversation: it covered **one campaign class** (plain ERC-20 balance, plain
time-weighted proportional scoring; `Rebasing`, `Eligibility`, `Forwarding` and
`ScoringRule` exist as typed classes precisely because those are *not* yet
reconstructible); it compared **shares over a measured subset**, not all
recipients, absolute amounts, or a root match; and **nothing was disproved** —
Merkl computed this campaign correctly, which is the expected outcome for an
attestation product and the absence of a dramatic demo.

**The finding that reframes the roadmap:** the experiment succeeded *without
using the engine*. `paralens-incentives` imports exactly three things from core —
a HyperSync log streamer, a query builder, and `BlobStore` — and none of
`l1_evidence`..`l6_economic`, registry or pricing. It is a sibling pipeline over
raw `Transfer` logs. Anyone with an indexer could have built it.

So the wedge that worked does not exercise what makes ParaLens differentiated.
The capability is **independent reconstruction**, and it supports two branches:

```
          ┌──────────── reconstruction ────────────┐
          ▼                                        ▼
      ASSURANCE                                BEHAVIOR
 "computed correctly?"                 "what actually happened?"
```

Assurance is one entry point. Behavioral reconstruction — leverage, looping,
persistence, capital provenance, concentration, pre/post change — is the deeper
layer, and it is a cross-transaction problem, which is where L0–L6 becomes
load-bearing. The engineering sequence builds the capability in
`paralens-wallet` (whose behavioral engine already exists with an MEV-shaped
feature basis) and makes incentives its first consumer.

Two things this addendum does **not** change: §§1–3 of this document, and the
open question. **Whether a regulated distributor will pay remains untested, and
no amount of engine work substitutes for asking three of them.**

---

## What the documentation changed

Merkl describes itself as *"the infrastructure used by stablecoin issuers,
neobanks, fintechs, tokenized funds, and exchanges to distribute yield,
dividends, and rewards"* [researched]. That is not a DeFi-incentives framing —
it is payments infrastructure for regulated institutions. It matches the
measured customer list: Robinhood Earn, Coinbase Earn, Binance Earn, Trezor
Suite, tokenized funds (Bitwise, OpenEden, Clearstar) [measured].

Three specifics from the docs matter:

1. **"User reward share equals their contribution share"** is the *documented
   default* scoring method [researched] — confirming empirically what we
   measured (§2 of [`architecture.md`](architecture.md)). Gross position is
   derivable from Merkl for free. Exception: `max balance scoring` caps eligible
   balances, so capped campaigns break the identity and must be excluded or
   handled.
2. **Merkl already ships "Advanced Analytics… including reward distribution,
   liquidity source breakdowns, and engagement trends"** [researched]. Our index
   competes with a feature the distributor gives its customers.
3. **The computation is off-chain; only a merkle root goes on-chain.** The sole
   independent check is a bonded dispute window (1–2h, `disputeToken` +
   `disputeAmount`, refund on valid dispute, forfeit on invalid) [researched].

---

## The gap the documentation revealed

| Fact | Source |
|---|---|
| ~$451M distributed all-time through Merkl | [measured] |
| Rewards computed **off-chain**; only the root is on-chain | [researched] |
| Dispute window pays **no bounty** — a valid disputer only gets their bond back | [researched] |
| Merkl "operates independent dispute bots" — i.e. largely checks itself | [researched] |
| The reference dispute bot, `AngleProtocol/merkl-dispute`, was **archived April 2025** | [researched] |
| The public reward-files repo, `AngleProtocol/merkl-rewards`, was **archived April 2026** | [researched] |
| Code4rena audited Merkl in Nov 2025 — the **smart contracts**, not the computation | [researched] |

So: the claiming mechanism is audited and the allocation logic is not. The
transparency infrastructure built to allow independent verification has been
archived while volume grew. Nobody is economically funded to check the
computation, because the dispute game has a cost and no reward.

That is a real structural gap. Whether anyone will pay to close it is **not
established** — I am flagging a hypothesis, not a finding.

---

## The two candidates, ranked honestly

### A — Incentive Efficiency index *(spend ÷ independent capital)*

- **Evidence for:** the defect is measured and large. The flagship campaign
  advertises 4.75% APR and costs **~46% on the net equity behind it** (top 7
  recipients: $550.8M collateral on $52.2M equity, 10.6×, health factors
  1.02–1.03) [measured]. Rewards are concentrated — median top-10 share ~93%
  [measured] — so the analysis is cheap.
- **Evidence against:** ~$0.5–1.5M ARR ceiling across 3–6 real prospects, after
  excluding Merkl (competitor), Aave/Morpho (in-house) and Sentora (curator —
  the prior "buyer is the competitor" kill applies) [measured]. Merkl already
  sells adjacent analytics. And the *gross* half of the number is free from
  their API, so only capital provenance is differentiated.
- **Verdict:** publish it. Do not build a company on it.

### B — Distribution Assurance *(did the engine compute what the rules say?)*

- **Evidence for:** an unfunded, archived verification layer over $451M; buyers
  who are regulated institutions distributing yield and dividends to retail;
  a direct precedent in Proof-of-Reserves attestation, which became a paid market
  after FTX. It is also genuinely ParaLens-shaped — independent verification
  means you may **not** use Merkl's outputs as inputs, so you must reconstruct
  positions from events yourself. That is L0–L6 plus the position ledger.
- **Evidence against:** demand is **entirely hypothesised**. Attestation work
  often goes to audit firms rather than engine vendors. Merkl may read it as
  adversarial, which costs the partnership route. And it is the expensive
  architecture.
- **Verdict:** worth one week of buyer conversations before any code.

**Note the architectural opposition:** A trusts Merkl's numbers and is cheap
(state reads). B must distrust them and is expensive (full reconstruction). The
position ledger is optional for A and mandatory for B. Choosing wrong wastes a
month.

---

## The experiment that serves both

> Take one completed Morpho-on-Merkl campaign. Independently reconstruct each
> top-25 recipient's time-weighted position from chain events. Then compare
> against Merkl's published reward shares.

It resolves both products at once:

- **The residual is A's product.** Where our reconstruction and Merkl's shares
  agree, the difference between gross position and *independent* capital — debt,
  cross-protocol funding, provenance — is the efficiency number.
- **The disagreement is B's product.** Where they diverge beyond time-weighting
  and rounding, that is an unverified-computation finding, and the first
  evidence that assurance has something to sell.

**Kill criteria.** If reconstruction matches Merkl within tolerance *and* the
efficiency gap is small, both products die and the engine work was one campaign's
worth of effort, not a quarter's. If reconstruction is infeasible at acceptable
cost, B dies and A survives as a research artifact.

---

## What to build, in order

1. **Merkl ingestion** — pure API client. Campaign rules, recipients, TVL
   history, roots, sponsor dashboards. No engine work. (Anonymous rate limit is
   10 req/s; a developer key is needed for production and for the per-epoch
   tree-diff endpoints, which return 401 unauthenticated [measured].)
2. **Protocol state readers** — Aave `getUserAccountData`, Morpho `position()`,
   `balanceOf` for the 490 `ERC20LOGPROCESSOR` opportunities [measured]. Tens of
   lines each; no registry work. This alone yields leverage, entry/exit timing
   and post-campaign retention.
3. **Run the experiment.** Position reconstruction on 25 addresses for one
   campaign — the narrow version of the position ledger
   ([`incentive-integrity.md`](incentive-integrity.md) §7.1–7.2), scoped to one
   protocol rather than built generally.
4. **Then decide.** Only after the residual is known does it make sense to build
   either the general position ledger (B) or funding-lineage reconstruction (A).

Everything else from the earlier documents stays cut: the program-rule compiler
(campaign rules are already typed structs), JEV (there is no population to
score — ~200 recipients per campaign, ~10 that matter), identity clustering,
DEX round-trip forensics (2.6% of spend), and dashboards.

---

## The thing worth saying plainly

Three rounds of research have now each produced the same shape of result: the
technical thesis survives and the buyer keeps shrinking. Curator risk died
because the buyer was the competitor. Incentive efficiency is dying for the same
reason plus a 3–6 name market. The pattern is not bad luck — it is that we keep
choosing buyers who already have the capability in-house.

Distribution assurance is the first candidate in this sequence whose buyer
(a regulated institution's compliance function) *structurally cannot* build it
in-house, because the entire value is that the checker is independent. That is
the reason to test it — and the reason to test it by talking to people rather
than by writing code.

**Recommendation: one week of Merkl ingestion and state readers, run the
experiment on one campaign, and in parallel ask three regulated distributors
whether anyone independently verifies their reward computation. Decide after
both.** If capital provenance turns out to be the durable capability, the second
market question — grants, RWA flows, treasury diligence, source of funds — should
be opened before committing to incentives as the vertical.
