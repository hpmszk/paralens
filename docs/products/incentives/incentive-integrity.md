# Incentive Integrity — product specification

> **⚠ Revised 2026-09-22.** [`architecture.md`](architecture.md) supersedes the
> architecture (§5, §7) and buyer (§4, §8) sections below, on three measured
> points: (1) per-address time-weighted position is **derivable from Merkl for
> free** — reward share ≈ position share — so the position ledger is no longer
> the keystone; (2) the remaining work is mostly **state reads at block heights**,
> with only *capital provenance* needing the transaction graph; (3) the buyer
> universe is **~6–10 organizations**, which caps the business. §1–§3 (the market
> and the defect) stand unchanged.

**Status:** final. Synthesis of [`Idea.md`](Idea.md) (product shape) and
[`_idea.md`](_idea.md) (market research), corrected against (a) a full audit of
the engine on `product/incentives` and (b) a live measurement of the Merkl
market taken 2026-09-21.

Claims are tagged:

- **[measured]** — computed in this session from live APIs / chain state.
  Reproduction in §12.
- **[verified]** — read in the source tree, file and line cited.
- **[researched]** — external source, linked.
- **[assumed]** — inherited from the prior docs, *not* independently confirmed.

---

## 1. The market, measured

The prior docs argued the market was real from press coverage. It is no longer
necessary to argue: Merkl publishes it, and it was pulled in full.

**835 live opportunities, $699,848/day of incentive spend — $255M/year — against
$9.65B of incentivized TVL** **[measured]**.

| Cut | Finding **[measured]** |
|---|---|
| **By chain** | Ethereum $282.8K/d · Base $119.6K/d · Plasma $96.4K/d · Robinhood Chain $90.9K/d · Monad $61.9K/d · 20+ others |
| **Ethereum + Base** | **57.5% of all spend — $147M/yr, 333 opportunities.** Exactly the two chains ParaLens prices |
| **By protocol** | Morpho $328K/d · Aave $234K/d — **80.4% of all spend between two lending protocols** |
| **By action** | Explicit lending campaign types = **57.1%** of spend. DEX/LP types = **2.6%** |
| **Morpho + Aave on Ethereum + Base** | 77 opportunities, **$321K/d = $117M/yr — 46% of the entire market** |
| **Leverage-gated** | 22 campaigns whose rules *require* borrowing or looping: **20.7% of all spend**, $1.29B TVL |
| **Incentive dependency** | Across 65 material opportunities, **74.6% of advertised APR is incentive, not native yield** (daily-$-weighted) |
| **Campaign duration** | Mostly 1–8 days, continuously re-upped. The flagship runs 2026-09-18 → 2026-09-25 |

Three of these findings overturn assumptions in the prior docs:

1. **This is a lending-incentive market, not a liquidity-mining market.** DEX/LP
   campaigns are 2.6% of spend. Both prior docs, and the industry's framing
   generally, treat swap and LP campaigns as central. They are a rounding error.
   Round-tripping and wash-trading — hypotheses #1 and #4 in `Idea.md` — are
   detectors for 2.6% of the money.
2. **Chain coverage is not the binding constraint.** `_idea.md` §3 called it
   binding. Ethereum and Base carry 57.5% of spend, and ParaLens prices exactly
   those two **[verified: `PricingConfig::for_chain`, [economic_valuation.rs:164](../../../crates/core/src/economic_valuation.rs#L164)]**.
3. **The rules need no compiler.** Campaign `params` is a typed struct —
   `hooks` (including `healthFactorThreshold`), `blacklist`, `whitelist`,
   `computeScoreParameters.computeMethod: "genericTimeWeighted"`,
   `distributionMethodParameters.distributionSettings.{mode,side,targetAPR}`
   **[measured]**. There is no prose to compile. `Idea.md` §A — the Program-Rule
   Compiler — and JEV's flagship role in `_idea.md` §6 are both solving a problem
   that does not exist in this market.

---

## 2. The defect, measured

The largest campaign on Merkl is *Lend USDe on Aave (looping required)*:
$592M TVL, $65,879/day, 4.75% advertised APR, `nativeApr` 0.63% **[measured]**.

Its own description states the rule: *"users must also borrow and maintain a
health factor below 2."* The campaign's on-chain hook encodes it —
`hookType: 17, healthFactorThreshold: "2"` against the Aave V3 Pool
**[measured]**. **The program is explicitly paying for leverage.**

Its top 7 recipients — all EOAs, not vaults **[measured, `eth_getCode`]** —
hold, right now:

| | Amount **[measured, `getUserAccountData`]** |
|---|---|
| Combined Aave collateral | **$550.8M** |
| Combined Aave debt | **$498.6M** |
| **Combined net equity** | **$52.2M** |
| Implied leverage | **10.6×** |
| Health factors | **1.02 – 1.03**, all seven |

So the headline number:

> The program advertises **4.75% APR**. Annualized spend is **$24.0M**. Measured
> against the net equity actually standing behind the position, the effective
> cost of the capital it attracted is **~46% APR** — roughly **10× the
> advertised rate** **[measured]**.

Nobody is being defrauded. The whales are doing precisely what the campaign
asked. Merkl is computing the time-weighted integral honestly **[researched]**.
Every party is behaving correctly, and the program is still paying ten times
what it thinks it is paying, because **it pays on gross and capital is levered
10×**.

That is the product. Not "who cheated" — **"what did this actually cost per
dollar of real capital?"**

A second, free finding from the same data: all seven health factors sit at
1.02–1.03 **[measured]**. A ~2% USDe depeg liquidates half a billion dollars of
positions held by seven addresses, simultaneously. The incentive program
manufactured a concentrated liquidation cliff as a side effect. No one is
publishing that either.

---

## 3. The finding that reshapes the product: concentration

Rewards were pulled per recipient for the 14 largest Ethereum/Base
opportunities **[measured]**:

| Opportunity | Recipients | Top-10 share |
|---|---|---|
| Lend USDe on Aave (looping required) | 215 | **96.8%** |
| Deposit USDe as collateral, USDe/USDC 91.5% | 72 | **94.8%** |
| Lend RLUSD on Aave Horizon | 170 | **98.1%** |
| Sentora PRIME Main V2 (Morpho) | 116 | **94.7%** |
| Sentora mWIN Main V2 (Morpho) | 41 | **90.8%** |
| Sentora RLUSD Main V2 (Morpho) | 322 | 86.6% |
| Lend USD1 on Dolomite | 557 | 83.9% |
| Paypal USD Main V2 (Morpho) | 498 | 76.5% |
| sky.money USDS Flagship V2 (Morpho) | 227 | 66.2% |
| Lend USDG on Aave V4 Core Hub | 450 | 30.5% |
| Clearstar OpenEden Hybond (Euler) | 3 | 100% |
| UniswapV4 EDEN-USDT 1% | 28 | 99.6% |

*(Two further opportunities hit the API's 1,000-record pagination cap and are
excluded as incomplete.)*

**Median top-10 concentration: ~93%.** A $592M campaign has 215 recipients and
**10 that matter**. 25 addresses cover 99.8% of it.

This inverts the entire problem shape the prior docs assumed:

- **There is no population to score.** `_idea.md` §6 justifies JEV on "10M
  wallets ≈ $1k per pass". There are not 10M wallets. There are ~200, and ~10
  that carry the money. **JEV has no role in V1 at all.**
- **Identity clustering is irrelevant here.** These are large professional
  allocators operating openly at $50M–$600M scale. Nobody is hiding behind a
  thousand addresses; they do not need to.
- **Deep per-transaction reconstruction becomes economically trivial.** ParaLens
  is expensive per transaction and very deep. That is the wrong tool for
  scoring millions of wallets and exactly the right tool for forensically
  reconstructing 25 entities who received $24M.

Also measured: **only 50.5% of accrued rewards on the flagship campaign have
been claimed** — Merkl's API reports `amount` / `claimed` / `pending`
separately **[measured]**, which resolves the accrual-vs-claim methodology trap
without any extra work.

---

## 4. The best first product

> ### Incentive Efficiency: cost per dollar of independent capital.
>
> For each incentivized opportunity, one ratio:
>
> **annualized reward spend ÷ time-weighted independent capital attracted**
>
> published next to the advertised APR.

For the flagship campaign that reads: **advertised 4.75%, effective ~46%**.

Why this and not the alternatives:

| Candidate | Verdict |
|---|---|
| **Incentive Efficiency ratio** | **Chosen.** One number, adversarially interesting, directly financial, computable across the whole market, and it needs exactly the one engine capability ParaLens lacks and should build anyway |
| Bespoke per-campaign integrity audit (`_idea.md` §8) | Rejected as V1. Campaigns run 3–8 days; nobody buys a $15K audit of a 7-day campaign. The unit is wrong |
| Sybil / manufactured-activity detection (`Idea.md` framing) | Rejected. 93% of the money goes to ~10 open, professional addresses. There is nothing to unmask |
| Curator / vault risk analytics | Rejected — prior decision stands: the buyer is the competitor (Gauntlet, Block Analitica build in-house) |
| Allocator-side "is this APR real" feed | Deferred. Merkl already discloses the incentive/native split. Our edge starts one layer deeper, at capital quality |

**The unit of sale is the program, not the campaign.** Campaigns are 7-day
instruments; *programs* re-up them continuously. Ethena Liquid Leverage is
$85.8M/yr across 9 opportunities and 4 chains; Robinhood Earn $13.5M/yr;
Coinbase Earn $11.0M/yr **[measured]**. A sponsor spending $85M/yr on leverage
incentives, with no independent measure of what it is buying, is a plausible
buyer of a continuous measurement at $100–250K/yr — and that is a far better
shape than ten $15K one-off audits.

**Weight, don't exclude** survives intact and is now structural rather than
diplomatic: the output is a *rate*, not a list of accused wallets. There is
nobody to accuse.

---

## 5. Where ParaLens is genuinely needed — and where it is not

Intellectual honesty first, because it determines the build order.

**The §2 number did not require ParaLens.** It came from one `eth_call` per
address to Aave's `getUserAccountData`. Anyone could compute it for this
campaign this afternoon. If the product were "one striking number about one Aave
campaign", there would be no company.

The product is the *systematic, time-weighted, cross-protocol* version, and each
of those words is a wall the cheap method hits:

| Requirement | Why the cheap method fails | ParaLens |
|---|---|---|
| **Systematic** across 835 opportunities and 80+ protocols | `getUserAccountData` is an Aave convenience view. Morpho — the *larger* half of the market at $328K/d — has no equivalent; positions must be reconstructed from events per market | Typed `MorphoActionRef` with market id, `on_behalf`, `receiver`, amounts **[verified, [morpho.rs](../../../crates/core/src/morpho.rs)]**; 9 of 13 corpus fixtures are Morpho **[verified]** |
| **Time-weighted** over the campaign window | A view call is a point-in-time snapshot; the reward is a time integral. Leverage on day 1 ≠ leverage on day 7 | Position ledger + integration (§7.1–7.3) — the work to be done |
| **Cross-protocol** netting | Aave says equity is $52.2M. But that equity may itself be borrowed on Morpho. $52.2M is an **upper bound** on independent capital; the true figure is lower and only a cross-protocol reconstruction finds it | L0–L6 is protocol-agnostic; one classified transaction stream covers every venue at once |
| **Correct beneficiary** | Positions held via smart accounts, 4337 bundlers, Safes and vaults attribute to the wrong address under `tx.from` | Actor election across 4337 / Safe / relayers, `actor_ne_signer` on every row **[verified]**; corpus-proven on Base via a 4337 UserOp **[verified: `lending/base_morpho_deposit`]** |
| **Reproducible** by a third party | An audit number a sponsor may dispute must be re-derivable | Chain-derived pricing (Chainlink + V2/V3 spot at historical blocks) with a `price_snapshot_id` per row **[verified]**; L1–L6 pure given L0, corpus runs with zero network **[verified]** |

So the honest build sequence is: **use Aave/Ethena as the free headline
(cheap, dramatic, publishable now); build the product on Morpho** (where the
cheap method does not exist and ParaLens is deepest); generalize after.

---

## 6. Engine audit: what is real, what is missing

### 6.1 Strong and underclaimed by the prior docs

- **One RPC seam.** `ChainProvider` is two required methods **[verified]**; L1–L6
  are pure. The corpus runs with zero network and zero env vars — currently 13
  fixtures, **green** **[verified: `cargo test -p paralens-core --test corpus`]**.
- **Ingestion is already multi-chain** — Ethereum, Base, Arbitrum, Optimism,
  Polygon, plus `Other(u64)`, each with a HyperSync endpoint **[verified]**.
- **The bulk pipeline shape exists end to end.** `chain_worker` ingests a block
  range, classifies L0–L6 in canonical order, projects to a warehouse row and
  materializes per-subject rollups **[verified]**. A campaign run is this with a
  different filter.
- **Campaign-scoped ingestion has a query builder** — `protocol_activity_query`
  captures both `tx.to` and `log.address`, catching bundler- and
  aggregator-routed traffic **[verified, [wallet_query.rs:173](../../../crates/core/src/wallet_query.rs#L173)]**.
  Caveat: **no callers** — the builder exists, the wiring does not.
- **Evidence is first-class.** `Motif` carries actor, counterparties, input /
  output / fee edges, registry evidence and typed refusals **[verified]**. The
  evidence graph of `Idea.md` §7 is a rendering problem, not new inference.
- **Invariants G1/G4/G5/G6/G8 enforced on every fixture** **[verified]** — the
  credibility backbone for anything audit-flavored.

### 6.2 The keystone gap — **closed 2026-09-22**

> **⚠ This section described the state of the tree before 2026-09-22 and is kept
> for the record.** The gap it calls "not partial — a typed stub with no write
> path" has since been closed by §7.1 and §7.2 of this document
> (`2b2cc1c`, `7812d7d`, `eb769c6`, `1355a98`, `deb5eae`). **Three of the four
> confirmations below are now false.** The corrected state is in §6.2a.

1. ~~`PositionDelta.asset_deltas` / `.debt_deltas` are constructed `Vec::new()` at
   both sites and populated nowhere in the workspace.~~ **Now populated.**
2. ~~`PositionStore` has a `position_accounts()` reader and **no writer**.~~
   **Writer exists.**
3. ~~Both impls return `Ok(Vec::new())`.~~ **Both impls are real.**
4. ~~No `position_accounts` migration exists; `apply_report` consumes only
   `priced_deltas`.~~ **Migration exists; `apply_report` consumes both streams.**

### 6.2a Corrected state — what is built, and where the gap moved

| Capability | State **[verified 2026-09-23]** |
|---|---|
| Position quantities at L6 | **Built.** `attach_quantities` ([position_delta.rs:414](../../../crates/core/src/l6_economic/position_delta.rs#L414)) and `attach_morpho_quantities` (`:561`), wired at [builder.rs:87](../../../crates/core/src/l6_economic/builder.rs#L87), driven from [analysis.rs:398](../../../crates/core/src/analysis.rs#L398). **8 corpus fixtures pin non-zero quantities** |
| Position ledger writer | **Built.** `upsert_position_account` ([storage.rs:65](../../../crates/wallet/src/position_accounting/storage.rs#L65)); real impls at [engine.rs:205](../../../crates/wallet/src/position_accounting/engine.rs#L205) and [pg_store.rs:134](../../../crates/wallet/src/position_accounting/pg_store.rs#L134) |
| Migration | **Built.** [`20260922100000_position_accounts.sql`](../../../crates/wallet/migrations/20260922100000_position_accounts.sql), PK `(chain_id, subject_address, venue, kind, asset)` |
| `apply_report` | **Built.** Consumes `position_deltas` via `apply_position_deltas` ([engine.rs:425](../../../crates/wallet/src/position_accounting/engine.rs#L425), body `:457-510`) alongside `priced_deltas` |

**Where the gap actually is now:**

1. **Position state is computed every run and discarded.** Every production
   driver builds an `InMemoryPositionStore`, replays, reads four PnL scalars and
   drops the store — [economics.rs:82](../../../crates/wallet/src/wallet_engine/economics.rs#L82),
   [reconciliation/replay.rs:46](../../../crates/wallet/src/reconciliation/replay.rs#L46),
   [report/pnl.rs:65](../../../crates/wallet/src/presentation/report/pnl.rs#L65).
   `PgPositionStore` is constructed **only in tests**, and there is no production
   reader of `position_accounts()` anywhere.
2. **PG reorg bug.** `PgPositionStore::checkpoint` / `rewind_to_block` snapshot
   and delete `inventory_accounts` only
   ([pg_store.rs:246](../../../crates/wallet/src/position_accounting/pg_store.rs#L246), `:346`),
   so a PG-backed reorg strands position balances in the future. The in-memory
   store handles this correctly.
3. **No loop or recursion detection anywhere** — zero hits for `recursion`,
   `loop_depth`, `looping`, `resupply` outside a price-derivation guard.
4. **Quantity coverage is Morpho-only in practice.** The generic edge path in
   `attach_quantities` exists for Aave-shaped motifs, but **no fixture pins a
   non-Morpho lending quantity** and there are zero Aave fixtures.
5. `PositionAccount.collateral_lots` / `.debt_lots` are dead; `DebtLot` is never
   constructed. Unrealized PnL reads inventory only.

So the wallet layer now answers *"what were this address's supplied and borrowed
balances per venue?"* — it just throws the answer away at the end of each run.
The remaining work is exposure and trajectory, not accounting.

### 6.3 Other gaps, re-ranked against the measured market

| Gap | Severity **now** |
|---|---|
| **No reward/claim vocabulary** — no `RewardClaim` motif, no claim intent, zero merkl/airdrop entries in the registry **[verified]** | **High** — but cheap: the Merkl Distributor is one address on *every* chain, `0x3Ef3D8bA38EBe18DB133cEc108f4D14CE00Dd9Ae` **[researched]**. One registry entry + one event + one motif |
| ~~**No typed Aave action**~~ — **DONE 2026-09-23.** [`aave.rs`](../../../crates/core/src/aave.rs) decodes Supply/Withdraw/Borrow/Repay/LiquidationCall with reserve, `onBehalf`, initiator and amount; `attach_aave_quantities` fills position quantities and uses the emitting pool as the venue. Two corpus fixtures (`aave_v3_supply_weth`, `aave_v3_borrow`) | **Closed.** Remaining: no Base Aave contract entries |
| **Euler: zero registry coverage** (0 contracts, 0 events) **[verified]** | **Low** — $15K/d |
| **Registry is Ethereum-shaped** — 74 contracts on chain 1, **1** on Base **[verified]** | **Medium** — mitigated by 58 chain-agnostic events + 49 selectors that resolve by `topic0` across chains |
| Round-trip detection is intra-transaction only **[verified]** | **Low** — serves the 2.6% DEX slice |
| No funding lineage; no CL tick geometry; pricing beyond 2 chains | **Low for V1** — but cross-protocol funding lineage is what turns the §2 upper bound into a true figure. Schedule it, don't front-load it |

### 6.4 Remove

- `crates/wallet/src/smart_money.rs` and the smart-money leaderboard in
  `chain_worker` — out of scope per the two-layer cleanup, still in the tree
  **[verified]**, and the wrong rollup (keyed on *signer*; incentive accounting
  is keyed on *beneficiary*).
- The `PositionDelta` stub fields — populate (§7.1) or delete.
- `protocol_activity_query` as dead code — wire (§7.5) or drop.
- **From scope:** the Program-Rule Compiler, JEV, identity clustering, the
  evidence-graph UI, and everything in `Idea.md` §10.

---

## 7. Engine changes, in dependency order

1. ~~**Populate position quantities.**~~ **DONE 2026-09-22.** `attach_quantities`
   and `attach_morpho_quantities` fill `PositionDelta.asset_deltas` /
   `.debt_deltas` at L6 from TVFG edges; 8 corpus fixtures pin the quantities.
   See §6.2a.
2. ~~**Position ledger with a write path.**~~ **DONE 2026-09-22.**
   `upsert_position_account`, the `position_accounts` migration and the
   `apply_report` branch all exist; keyed
   `(chain_id, subject_address, venue, kind, asset)`. See §6.2a.
   **Remaining:** no production path reads or persists the result, and
   `PgPositionStore`'s checkpoint/rewind does not cover `position_accounts`.
3. **Time-weighted exposure.** Integrate balance over a campaign window per
   `(beneficiary, venue, side)`: time-weighted and max exposure, duration, entry
   and exit block, plus the same over a post-campaign window. *Unblocks the
   denominator.*
4. **Independent capital and the efficiency ratio.** Per beneficiary per window:
   gross supplied, gross borrowed, net equity, recursion depth, implied
   leverage; then spend ÷ time-weighted independent capital. Arithmetic over
   step 2 — no new inference. *This is the product.*
5. **Campaign-scoped ingestion.** Wire `protocol_activity_query` into the
   `chain_worker` path. Pure wiring; downstream consumers are already
   address-agnostic.
6. **Reward-leg classification.** Merkl Distributor into the registry + claim
   event + `RewardClaim` motif; fixtures on Ethereum and Base.
7. **Typed Aave action** (`AaveActionRef`: reserve, side, `onBehalf`, amount) and
   Base Aave contract entries. *After the first published report, not before.*
8. **Deferred:** cross-protocol funding lineage, generalizing `MorphoActionRef`
   into `ProtocolActionRef`, CL tick geometry, pricing for chains 3–5, registry
   breadth, cross-tx round-trip pairing.

---

## 8. Go to market

1. **Publish the index, don't sell an audit.** Compute the efficiency ratio for
   the top ~40 Ethereum/Base opportunities and publish it beside the advertised
   APR, continuously. Every input is public: opportunities, campaign rules,
   per-recipient rewards, chain state. **No customer, no integration, no
   permission required.** This is simultaneously the demand generation, the
   product demo and the §9 experiment.
2. **The reframe makes it publishable.** It names no wallet as fraudulent and
   accuses no growth team. It reports a *rate*. That is what makes it survivable
   to publish about live programs rather than only finished ones.
3. **Sell continuous measurement to program sponsors** — Ethena ($85.8M/yr),
   Robinhood Earn ($13.5M/yr), Coinbase Earn ($11.0M/yr), and the long tail of
   protocol and vault sponsors **[measured]**. Target $100–250K/yr per program,
   not $15K per campaign. The payer is the program owner, never the growth team
   whose KPI is under measurement — that risk from `_idea.md` §4 stands.
4. **Platform partnership with Merkl, eyes open.** Merkl is both the best
   distribution partner and the most likely party to build this. The chosen
   framing is specifically the one thing they cannot credibly sell about
   themselves — a grade on their own metric. Build the cross-program corpus
   fast; it is the only compounding asset.

---

## 9. The experiment, and the kill criteria

**The experiment** (no customer required):

> For the top 40 Ethereum/Base opportunities — $321K/day, 46% of the market —
> compute time-weighted independent capital and publish
> advertised APR vs effective cost per real dollar.

**Kill criteria:**

- The median gap between advertised and effective cost is small — i.e. capital
  is mostly unlevered and TVL is mostly real; **or**
- the gap is large but entirely reproducible from protocol view functions
  (`getUserAccountData` and equivalents), so the systematic engine adds nothing
  a script cannot; **or**
- after publication, no sponsor spending >$5M/yr will pay for continuous
  measurement.

The second is the sharpest risk and deserves a decision gate at week 2: if
Morpho positions turn out to be reconstructible from a convenience view rather
than from event history, the moat is thinner than §5 claims.

---

## 10. Four weeks

| Week | Work | Gate |
|---|---|---|
| **1** | Publish the Aave/Ethena case study from `getUserAccountData` — it is already computed (§2). Simultaneously: wire campaign-scoped ingestion (§7.5) and classify the flagship Morpho opportunities' full transaction history | Case study out; every participant transaction classified |
| **2** | Position quantities (§7.1) and the position ledger (§7.2). Corpus extended to pin quantities on the 9 Morpho fixtures | `cargo test --workspace` green; supply/borrow balance reproducible at any block. **Decision gate on the §9 second kill criterion** |
| **3** | Time-weighted exposure (§7.3) and the efficiency ratio (§7.4). Reward-leg classification (§7.6) | The ratio computes end to end for 40 opportunities |
| **4** | Publish the index. Take it to the 5 sponsors spending >$2M/yr | A published index, or a kill decision |

**Do not build:** the rule compiler, JEV integration, identity clustering,
dashboards, multi-chain breadth, self-serve, or anything else before the index
exists.

---

## 11. Corpus obligations

Per [THE RULE](../../../CLAUDE.md), this work lands fixtures or it is not done.
Current state: 13 fixtures — 9 Morpho lending, 1 MEV swap, 2 behavioral, 1 Base
— **green** **[verified]**.

Minimum additions:

- Merkl `RewardClaim` on Ethereum and on Base.
- A **looped** Morpho position — supply → borrow → resupply in one transaction —
  pinning recursion depth and the gross/net split.
- An **Aave V3** supply and an Aave V3 borrow. There are currently **zero** Aave
  fixtures **[verified]** despite Aave being 33% of the market.
- A Morpho supply funded by a borrow in an *earlier* transaction — commit
  `"pending": true` until §7.2 lands. This is exactly what `pending` is for.
- Quantity assertions on the 9 existing Morpho fixtures, alongside §7.1.

---

## 12. Reproduction

All §1–§3 figures, 2026-09-21:

```bash
# 835 live opportunities (paginate to exhaustion)
curl -s "https://api.merkl.xyz/v4/opportunities?status=LIVE&items=100&page=N"

# campaign rules: hooks, healthFactorThreshold, blacklist, computeMethod
curl -s "https://api.merkl.xyz/v4/campaigns?opportunityId=11521673201667687989&items=1"

# per-recipient accrued / claimed / pending
curl -s "https://api.merkl.xyz/v4/rewards?chainId=1&campaignId=0xb9f6b6...81f7&items=100&page=N"
```

Leverage of the top recipients: `eth_call` to the Aave V3 Pool
`0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2`, selector `0xbf92857c`
(`getUserAccountData(address)`); words 0 and 1 are `totalCollateralBase` and
`totalDebtBase`, both 1e8-scaled USD; word 5 is the health factor, 1e18-scaled.

Known limits of the §2 figure: `getUserAccountData` returns the user's *entire*
Aave position, not the USDe reserve alone; it is a point-in-time snapshot, not
the campaign-window integral; and net equity is an **upper bound** on
independent capital, since that equity may itself be borrowed elsewhere.
Removing all three limitations is precisely what §7 builds.

---

## 13. Bottom line

The idea survives, and the live data makes it considerably stronger than either
prior document argued — but the product is not the one either of them specified.

**What is now established rather than assumed:** a $255M/yr, continuously
observable, fully public market; 46% of it on the two chains and two protocols
ParaLens knows best; a structural defect worth ~10× on the flagship program; and
a recipient concentration (~93% to 10 addresses) that makes deep reconstruction
cheap instead of prohibitive.

**What is now excluded:** sybil detection, rule compilation, JEV, DEX-volume
forensics, and the per-campaign audit as a unit of sale. Each was a reasonable
guess before the market was measured; each is wrong after.

**What remains genuinely uncertain, in order:**

1. **Does the moat hold?** The flagship number fell out of one Aave view call.
   The thesis depends on Morpho-class positions *not* being reconstructible that
   way, and on time-weighting and cross-protocol netting mattering enough to pay
   for. Week 2 answers this, and it is the honest place to kill the project.
2. **Will a sponsor pay?** Ethena is spending $85.8M/yr with no independent
   measure of what it buys. That is a strong prior and still a prior.
3. **Is it a feature of Merkl?** They hold the distribution, the rules and the
   payout data. The chosen framing is the one grade they cannot issue about
   themselves. That is a real moat and a narrow one.

~~**The keystone is two weeks of engine work.**~~ **Superseded 2026-09-23.**
Cross-transaction position accounting landed on 2026-09-22 (§6.2a): quantities,
writer, migration and the `apply_report` branch all exist and are corpus-pinned.
What remains is not accounting but *exposure* — every production driver computes
position balances and discards them. The follow-on plan treats behavioral
reconstruction as the capability and incentive assurance as one application of
it, rather than as this document's single product.
