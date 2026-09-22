# Incentive Integrity — architecture and commercial reality (revision 3)

**Status:** supersedes the architecture and buyer sections of
[`incentive-integrity.md`](incentive-integrity.md). Measured 2026-09-22 against
the live Merkl API (195 endpoints) and Ethereum state.

Tags: **[measured]** computed here · **[verified]** read in the source tree ·
**[researched]** external source.

---

## 0. Three corrections, stated first

| # | Prior position | What the data shows |
|---|---|---|
| 1 | Build a position ledger from transaction history to get time-weighted exposure | **Reward share ≈ time-weighted position share**, confirmed empirically (§2). Gross exposure is derivable from Merkl for free. Only the *capital structure behind it* needs chain reconstruction |
| 2 | "Rewarded address did nothing" → beneficiary ≠ actor is the wedge | **False for the cited example.** `0xb11c…940d` holds 42.06M shares — **68.9% of the $62M vault**. The campaign type rewards *holding*, and holding emits no transactions. Merkl also already forwards vault rewards to end users automatically (§4) |
| 3 | Sell continuous measurement to program sponsors | **The buyer universe is ~6–10 organizations** (§6). This is the hard finding of this revision and it caps the business |

---

## 1. What Merkl already gives you — free and public

195 endpoints **[measured]**. The ones that matter:

| Need | Endpoint | Status |
|---|---|---|
| Every live campaign + TVL + APR + daily rewards | `/v4/opportunities/` | public |
| Campaign rules as a **typed struct** — hooks, `healthFactorThreshold`, blacklist, whitelist, `computeScoreParameters.computeMethod`, `distributionSettings.{mode,side,targetAPR}` | `/v4/campaigns/?opportunityId=` | public |
| On-chain campaign config decode | `/v4/config/decode/onchain/{chainId}/{campaignId}` | public |
| **Per-recipient accrued / claimed / pending** | `/v4/rewards/?chainId&campaignId` | public, paginated (1,000-record practical cap) |
| **Aggregate TVL history**, daily OHLC + avg + sample count | `/v4/opportunities/{id}/tvl-records` | public |
| APR history, split native vs incentive | `/v4/opportunities/{id}/apr-records`, `/native-apr-records` | public |
| Sponsor's own totals: distributed, campaigns, wallets, **claim rate** | `/v4/creators/{creator}/dashboard` | **public** |
| Operator relationships (claim-on-behalf) | `/v4/users/{address}/operator/{operatorAddress}` | public |
| Historical token prices | `/v4/tokens/prices/history` | public |
| Block ↔ timestamp | `/v4/block-timestamp/*` | public |
| Per-epoch reward diffs between merkle trees | `/v4/historical/campaign/{id}`, `/v4/historical/recipient/{addr}` | **requires `x-api-key`** (401) |
| Overdistribution clawback debt | `/v4/leaves/{recipient}/debt` | public |

The user's instinct is correct and now bounded: **do not rebuild eligibility.**
Merkl has solved incentive → eligibility → reward, including history, and hands
most of it over for free. One gate: per-epoch tree diffs need a developer key
(`/v4/developer/keys/`).

---

## 2. The finding that resizes the engine work

Under `computeMethod: "genericTimeWeighted"`, reward is proportional to
time-weighted contribution. So reward share should equal position share. Tested
against the flagship Aave/USDe campaign — Merkl reward share vs live `aEthUSDe`
balance share, top 7 recipients **[measured]**:

| Reward share | Balance share | Δ |
|---|---|---|
| 27.9% | 30.2% | −2.3 |
| 24.9% | 23.9% | +1.0 |
| 18.7% | 21.3% | −2.6 |
| 8.7% | 9.5% | −0.8 |
| 5.2% | 5.6% | −0.4 |
| 3.9% | 6.1% | **−2.2** |
| 3.2% | 3.5% | −0.3 |

They track closely. Two consequences:

1. **Per-address gross time-weighted position is free:**
   `address_TWA_position ≈ reward_share × campaign_TWA_TVL`, with
   `campaign_TWA_TVL` from `tvl-records`. **No transaction reconstruction needed
   for the numerator.**
2. **The residual is itself signal.** Reward share below balance share means the
   address entered late; above means it is exiting. Row 6 (3.9% of rewards,
   6.1% of the pool) entered recently. Entry/exit timing falls out of the
   comparison for free.

This substantially shrinks the engine work described in
[`incentive-integrity.md`](incentive-integrity.md) §7.1–7.3. The time-weighted
*position ledger* is no longer the keystone for gross exposure.

---

## 3. What is left for ParaLens — precisely

Merkl answers *"who was rewarded, and for how much contribution."* It does not
answer anything about the capital behind that contribution.

| Question | Merkl | How to get it | Needs the tx graph? |
|---|---|---|---|
| Gross time-weighted position | **yes** (derived, §2) | reward share × TVL history | no |
| Entry / exit timing | **yes** (derived, §2) | reward share vs current balance | no |
| **Is the position levered?** | no | balance reads: debt tokens, `getUserAccountData`, Morpho `position()` per market | **no — state reads at block heights** |
| **Cross-protocol netting** (Aave equity funded by a Morpho borrow) | no | balance reads across protocols at the same block | **no — state reads** |
| **Post-campaign fate** (did capital stay?) | no | balance reads after `endTimestamp` | **no — state reads** |
| **Where did the capital originate?** | no | transfer/funding lineage backwards from first deposit | **yes** |
| **Do N addresses share one capital source?** | no | funding graph | **yes** |
| Correct beneficiary through smart accounts | partly (§4) | actor election **[verified]** | yes |

**The architectural conclusion:** most of the remaining value is *state reads at
block heights*, not full L0–L6 classification of every participant transaction.
Only **capital provenance** — the last two rows — genuinely requires ParaLens's
transaction graph. That is the differentiated core, and it is narrower than the
prior document assumed.

---

## 4. Doc 2 corrected: beneficiary vs actor

The premise — *"the rewarded address did nothing"* — does not survive checking
**[measured]**:

| Address | Type | Vault shares held | Aave collateral | Aave debt |
|---|---|---|---|---|
| `0xb11c93f0…BceA940d` | EOA, 144 txs | **42,056,887 (68.9% of the $62M vault)** | $0 | $0 |
| `0xD00e0079…E512a5Fc` | EOA, 216 txs | 3,081,265 (5.0%) | **$115,703,498** | **$0** |

`0xb11c` holds more than two thirds of the vault. Its Etherscan history looks
like nothing but claims because the campaign type is `ERC20LOGPROCESSOR` — it
rewards **holding a balance**, and holding emits no transactions. Deposit once,
then only claim.

The general point (beneficiary ≠ actor) is real but largely handled upstream:
Merkl maintains an auto-detected forwarder list and allocates rewards
"to the end users rather than to the contract itself" **[researched]**, with a
public checker at `forwarders.merkl.xyz`. The vault-intermediary case — the main
one — is Merkl's problem, already solved. What remains for actor election is
smart accounts, Safes and relayers, where ParaLens is genuinely differentiated
**[verified: `lending/base_morpho_deposit`, a Base 4337 UserOp]** — but that is a
correctness detail, not a wedge.

**A more useful finding from the same two addresses:** both are *completely
unlevered*. `0xD00e` holds $115.7M of Aave collateral with **zero debt**. Against
the Ethena campaign's 10.6× leverage, this says leverage appears **where the
campaign rewards it** (Ethena mandates health factor < 2) and not otherwise.

That is better for the product than uniform leverage would be: the variance
across campaigns *is* the signal. An index where every entry reads the same
carries no information.

---

## 5. Technical architecture

```
  Merkl API  ──────────────────────────────────┐
   /opportunities   → campaign universe        │
   /campaigns       → typed rules (hooks,      │   THE UPSTREAM LAYER
                      HF threshold, method)    │   (do not rebuild)
   /rewards         → recipients + amounts     │
   /tvl-records     → aggregate TWA TVL        │
   /creators/*      → sponsor totals, claim %  │
                                               │
              ┌────────────────────────────────┘
              ▼
   ┌──────────────────────────────┐
   │ Derivation (no chain access) │   reward_share × TWA_TVL → gross position
   │                              │   reward_share vs balance → entry/exit
   └──────────────┬───────────────┘
                  ▼
   ┌──────────────────────────────────────────────┐
   │ State reader — balances at block heights     │   leverage, cross-protocol
   │ per protocol adapter (Aave / Morpho / Euler) │   netting, post-campaign
   │ cheap: eth_call, no trace, no classification │   fate
   └──────────────┬───────────────────────────────┘
                  ▼
   ┌──────────────────────────────────────────────┐
   │ ParaLens L0–L6  ← ONLY for capital provenance│   funding lineage,
   │ transaction graph, actor election            │   shared-source detection
   └──────────────┬───────────────────────────────┘
                  ▼
        Incentive Efficiency index
```

Three deliberate properties:

- **Protocol adapters are state readers, not decoders.** An Aave adapter is
  `getUserAccountData` — genuinely small. A Morpho adapter is **not**:
  `position()` returns *shares*, and converting them to assets needs `market()`
  totals, the virtual-shares offset and the `accrueInterest` math, plus
  `idToMarketParams` and an oracle call for USD. Budget four calls and real
  interest arithmetic there, not a one-liner. You need
  adapters for the protocols that carry the spend — Morpho and Aave are 80.4%
  **[measured]** — not for 681 campaigns.
- **ParaLens is invoked last and narrowly**, on ~25 addresses per campaign
  (top-10 concentration is ~93% **[measured]**), only to answer provenance. This
  is the opposite of the "classify every participant transaction" plan and it is
  far cheaper.
- **Campaign type routes the adapter.** `type` (`AAVE_SUPPLY`,
  `MORPHOCOLLATERAL`, `ERC20LOGPROCESSOR`, …) plus `identifier` tells you which
  reader to call. `ERC20LOGPROCESSOR` — 490 of 835 opportunities **[measured]** —
  is just `balanceOf` on the identifier token.

**Revised engine work.** The keystone in `incentive-integrity.md` §7 (position
ledger built from transaction history) drops in priority. What is actually
needed first:

1. A **state-reader layer** with Aave and Morpho adapters — new, small, no
   engine change.
2. **Merkl ingestion** — new, pure API client.
3. **Funding-lineage reconstruction** over ParaLens L0–L6 — this is the genuine
   engine work and it is the only defensible part.
4. The position ledger (§7.1–7.2 of the prior doc) becomes *optional*, needed
   only when a protocol has no state view or when intra-window dynamics matter.

---

## 6. What is payable — the hard finding

Sponsor dashboards are public, so the buyer universe can be measured directly.
355 distinct organizations after deduping alias addresses; **~$451M distributed
all-time across all of Merkl** **[measured]**.

| All-time distributed | Distinct organizations |
|---|---|
| > $25M | **~4** (Aave $111.3M, Ethena ACI $54.5M, one unnamed org $51.5M, Sentora $35.8M) |
| > $10M | ~6 |
| > $5M | **~8** |
| > $1M | ~15 |

**That is the whole addressable buyer set for a six-figure contract: roughly
6–10 organizations.** And it includes parties who cannot or will not buy:

- **Merkl itself** ($7.0M distributed) — a competitor for this exact product.
- **Aave and Morpho** — protocol teams with in-house data capability.
- **Sentora** — a curator; the prior decision (buyer = competitor) applies.

Realistically that leaves **3–6 genuine prospects**: Ethena ACI, Arbitrum DRIP,
the unnamed $51.5M org, and a thin tail. At $100–250K/yr that is **$0.5–1.5M ARR
at full penetration** of a set that small.

This does not kill the idea, but it forecloses the "venture-scale standalone
company" framing. It is a boutique, high-margin service business, or it is a
capability that must find a second market.

**One free signal worth noting:** claim rate varies from **1.7% to 100%**,
median 87% across material sponsors **[measured]**. Several sponsors are
distributing rewards that almost nobody claims — budget burned with no behavior
purchased at all. That is a second, entirely different leakage story, visible
without any chain work.

---

## 7. Recommendation

**Build the index; do not yet build the company around it.**

1. **Week 1 — no engine work.** Merkl ingestion + Aave/Morpho state readers.
   That alone produces gross position, leverage, entry/exit timing and
   post-campaign retention for the top 40 Ethereum/Base opportunities. Publish
   it. Every input is public.
2. **Week 2 — the honest test.** Does capital provenance (the one thing needing
   ParaLens) change any conclusion the state readers already reached? If a
   `getUserAccountData` loop plus Merkl's API answers the question, then the
   engine is not the product and the index is a research artifact, not a
   business. **This is the kill gate, and it arrives before any engine work.**
3. **Only if provenance matters** — build funding-lineage reconstruction on
   L0–L6, which is the genuinely differentiated capability.

The sequencing matters because §6 says the market cannot absorb a large
engineering investment. Spend a week of API plumbing before spending a month of
engine work.

**The second market question should be asked now, not later.** If capital
provenance is the real capability, incentive programs are one application of it
— and, per §6, a small one. Grants, RWA flows, treasury diligence and exchange
source-of-funds all ask "where did this capital come from and is it independent."
That question deserves its own investigation before committing to incentives as
the vertical.

---

## 8. Reproduction

```bash
# campaign universe, rules, recipients, TVL history  (all public)
curl -s "https://api.merkl.xyz/v4/opportunities?status=LIVE&items=100&page=N"
curl -s "https://api.merkl.xyz/v4/campaigns?opportunityId=11521673201667687989&items=1"
curl -s "https://api.merkl.xyz/v4/rewards?chainId=1&campaignId=0xb9f6b6…81f7&items=100&page=N"
curl -s "https://api.merkl.xyz/v4/opportunities/15010816180626404311/tvl-records"
curl -s "https://api.merkl.xyz/v4/creators/ethena-aci/dashboard"
curl -s "https://api.merkl.xyz/docs/json"     # full 195-endpoint schema
```

State reads (Ethereum): `balanceOf` = `0x70a08231`; Aave V3 Pool
`0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2`, `getUserAccountData` = `0xbf92857c`
(words 0/1 = collateral/debt, 1e8 USD; word 5 = health factor, 1e18).
sky.money USDT Savings V2 vault = `0x23f5E9c35820f4baB695Ac1F19c203cC3f8e1e11`
(`totalAssets` = `0x01e1d114`, `totalSupply` = `0x18160ddd`).

**Limits.** Balances are point-in-time, not window integrals. Net equity is an
**upper bound** on independent capital — that equity may itself be borrowed
elsewhere, which is exactly what §3's provenance row exists to resolve. Sponsor
dedup is by economic signature (distributed, campaigns, wallets), so the org
count is approximate. Per-epoch tree diffs were not retrieved (API key required).
