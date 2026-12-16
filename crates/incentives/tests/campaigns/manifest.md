# Campaign fixtures — index

The hermetic regression suite for incentive derivation. Every fixture is a real
campaign frozen to disk — Merkl responses in `merkl.json`, chain reads in
`state.json` — so the suite runs with **zero network and zero env vars**.

Run: `cargo test -p paralens-incentives --test campaigns -- --nocapture`
Dump each report while iterating: `INCENTIVES_FIXTURE_DUMP=1 cargo test … -- --nocapture`

Mint a new one: `cargo run --bin incentives -- record --campaign <id> --dir <dir>`,
then add `state.json` (frozen `eth_call` reads) and `expected.json`, and review
before committing.

Invariants in [`invariants.rs`](invariants.rs) run on **every** fixture, before
the expectation check and regardless of `pending`.

| Fixture | Chain | Type | What it pins |
|---|---|---|---|
| `ethereum/aave_usde_looping` | 1 | `AAVE_SUPPLY` | The flagship: Ethena Liquid Leverage, which *requires* a health factor below 2. Full derive path end to end — share × TWA_TVL, account-wide Aave reads, ~10.8× leverage, and a **42% effective cost against a 4.75% advertised APR**. Also pins window clamping → `Provisional`, health-factor hook detection, spend taken from reported emission rather than the budget cap, and an abutting sibling that must *not* trip concurrency. |
| `ethereum/sky_usdt_vault_holding` | 1 | `ERC20LOGPROCESSOR` | The commonest campaign type — rewards a *held* balance, so participants can look inactive while holding most of a vault. Pins the no-chain-access path (leverage withheld, not invented) and, critically, that **29 abutting weekly siblings do not fire `TvlScopeMismatch`**; a non-strict interval test would refuse most of the market. |
| `base/morpho_usde_collateral` | 8453 | `MORPHOCOLLATERAL` | A real 5-address blacklist. Pins the refusal it forces: blacklisted capital sits inside the opportunity's TVL but outside the reward denominator, so gross — and everything downstream — is withheld. The only non-mainnet fixture. |
| `ethereum/verify_share_mismatch` | 1 | `ERC20LOGPROCESSOR` | **Synthetic, verify mode.** Two holders sit on 1800 and 200 units for the whole window, so reconstructed shares are 0.9/0.1 while the reward list claims 0.5/0.5. Nothing explains the gap — plain `genericTimeWeighted` scoring, no blacklist, no health-factor hook, no forwarding, both I5 anchors pass — so both land in `Unexplained`, the only class that counts as a finding. If a future change lets any explanation swallow this, `findings` drops to 0 and the fixture fails. |
| `ethereum/concurrent_campaign_overlap` | 1 | `AAVE_SUPPLY` | **Synthetic.** The flagship with its sibling stretched into genuine overlap. Pins the most dangerous quiet error in the design: concurrent campaigns each normalize shares to 1 over their own set while sharing one pool's TVL, so `share × TVL` inflates every position. Gross must be withheld. |
| `base/wrong_chain_state_read` | 8453 | `MORPHOCOLLATERAL` | A Base campaign handed chain access that serves Ethereum. The state is deliberately **readable** — both recipients carry account rows and health factors at both sampled blocks — so a run that ignored the chain would report leverage, independent capital and an effective cost describing *Ethereum* positions as this Base campaign's capital, with correct lineage and a hash that re-derives. Concentration (from Merkl, chainless) must survive; risk (from chain state) must not. `refusal_reasons_absent: StateReadFailed` pins that the run refuses **before** issuing a read. |
| `ethereum/vault_share_position` | 1 | `ERC20LOGPROCESSOR` | A vault-share campaign — the shape that was unmeasurable until 2026-09-24, worth **$25.5M/yr** live across two Sentora vaults. The recipient holds ERC-4626 shares; the *vault* holds the market position, so reading their Morpho position returned a confident zero. Pins that a zero-debt venue-scoped position yields an equity ratio of 1, an independent-capital figure and an effective cost, and that a position with no health factor stays out of the risk distribution rather than entering it as healthy. **Does not** pin reader selection — see the harness caveat below. |
| `ethereum/venue_scoped_gross` | 1 | `MORPHOSUPPLY` | A Morpho campaign sharing its pool with a sibling. Pins that a **read** `CampaignVenue` position replaces the `share x TVL` estimate: it needs no denominator, so a shared pool stops costing the campaign its gross, and it is `Exact` rather than bounded. Converts to USD only via a Merkl-published price, with lineage to match; a whole-account reading (Aave, Dolomite) is never substituted because it describes the address, not the campaign position. `TvlScopeMismatch` is still raised — the refusal is about the estimate and remains true. |
| `ethereum/aave_usde_retention_live` | 1 | `AAVE_SUPPLY` | **Real, cohort mode.** The flagship Ethena campaign (Sep 11–18 2026) recorded live with `incentives cohort --record` and replayed offline. The first cohort fixture over a real campaign and the first over a lending position: aEthUSDe `balanceOf` read at 8 points per window. 25 recipients holding 99.7% of rewards, reward-weighted retention **~0.916**. The next weekly campaign was paying from the post window's start, so `post_window_incentivized` is pinned true — this is capital that stayed *while incentives continued*. |
| `base/morpho_usde_collateral_retention_live` | 8453 | `MORPHOCOLLATERAL` | **Real, cohort mode, Base.** Ethena's USDe collateral campaign on Morpho Blue (Sep 10–17 2026), recorded live. `position(market, holder).collateral` read from the singleton at 8 points per window; 25 recipients holding 99.9% of rewards, retention **~1.027**. Steady holders read exactly 1 (collateral earns nothing), which pins that the read is raw collateral rather than a priced value. Both the baseline and the post window were paid for by sibling campaigns, and both flags are pinned. |
| `ethereum/cohort_lending_sampled` | 1 | `AAVE_SUPPLY` | **Synthetic, cohort mode.** The sampled-state method end to end: a farmer who exits 12h after the campaign is found by 2 of 8 post reads, so retained 0.25 and the reward-weighted aggregate is exactly **0.4375**. Pins `method: sampled_state`, `weighted_retention_bound: unknown`, and that no concurrent incentive is reported when no sibling overlaps. |
| `ethereum/cohort_morpho_collateral_open` | 1 | `MORPHOCOLLATERAL` | **Synthetic, cohort mode.** The chain tip is 10h past the campaign end: retention is not final, the post window is provisional and **no aggregate is published**. A recipient with one failed read is refused rather than measured on seven, so `reward_share_measured` is 0.8, not 1. Siblings that overlap the baseline and the post window set both `*_window_incentivized` flags. |

## Pending (known-gap) fixtures

Fixtures with `"pending": true` still run and must pass every invariant, but
their expectation mismatches are reported rather than failed. Flip `pending` off
in the same change that closes the gap.

_(none yet)_

## Cohort behavior (I9)

Two sections summarize a campaign's *population* rather than one recipient, and
both are pinned:

- **`ethereum/aave_usde_looping`** — the flagship's headline finding, reproduced
  from chain data. **Two addresses are half this program**; the top ten hold
  **96.4%** (HHI 0.187). Of the ten sampled recipients **seven sit below a 1.05
  health factor** (minimum 1.0221), and they carry **95.7% of the measured
  reward weight** — a ~2% adverse move reaches the liquidation boundary of
  nearly everything the campaign paid for, at once. Health factors are real
  archive reads of `getUserAccountData` word 5, which the adapter previously
  decoded and threw away.
- **`ethereum/sky_usdt_vault_holding`** — the absence half. No `state.json`, so
  no health factor is reported and the risk section must be **absent, not
  zeroed**. "Nobody measured" and "nobody at risk" are opposite findings that a
  zero would render identically; I9 enforces the distinction, and the renderer
  prints `not measured` rather than omitting the line.

Concentration is computed over **every** recipient (reward shares come from
Merkl for the whole set) while risk covers only the sampled subset and reports
that count itself. Concentration therefore carries `Lineage::trusted_merkl` and
under I8 must never be presented as verifying Merkl — it describes the
distribution Merkl published.

## Cohort mode (before / during / after)

`ethereum/cohort_enter_and_exit` — synthetic, and the shape the three-window
model exists for. Address A held **nothing** before the campaign, entered at its
start and withdrew one block after it ended; B held a steady position
throughout. A took **75%** of the rewards.

| | A (farmer) | B (steady) |
|---|---|---|
| `during_vs_baseline` | `none` — no ratio against a zero baseline | `1` |
| `retained_vs_during` | `0` | `1` |
| `absent_in_baseline` | **yes** | no |

**Reward-weighted retention: 0.25.** Three quarters of what this program paid
for was gone within 48 hours. An unweighted mean reads 0.5 and understates it,
because it lets B's small steady position count the same as A's dominant one.

The fixture also pins two things that are easy to get wrong:

- **An absent baseline has no ratio.** Reporting an infinity or a zero would
  both be wrong, so `during_vs_baseline` is `None` and `absent_in_baseline`
  carries the fact instead.
- **The retention horizon is settled by the resolved block's own timestamp.**
  `block_at_timestamp` returns the last block at *or before* the request, so a
  chain that stops short still answers — and reading that as "the horizon
  elapsed" would publish a figure computed over an interval that does not exist
  yet.

None of this says the campaign *caused* A to enter or leave. It says A was
absent before, present during, and gone after.

### Lending positions: sampled state reads

Transfer reconstruction cannot follow a lending position. An aToken's balance
grows with the liquidity index and emits no `Transfer`, and Morpho collateral
and supply live in the singleton's storage with no per-user token. Both venues
do offer an exact point read, so for `AAVE_SUPPLY`, `MORPHOCOLLATERAL`,
`MORPHOSUPPLY` and `MORPHOBORROW` cohort mode reads the position (the
campaign's own `targetToken` or `market`, never priced) at the midpoints of
eight equal slices of each window and takes each window's mean. The reads are
exact; the mean between them is not, so the aggregate carries bound `Unknown`
and renders with `~`. A recipient with any failed read is refused, never
measured on the reads that happened to succeed.

Merkl re-ups these programs weekly, so a post window is often paid for by the
next campaign. `concurrent_incentives` lists every sibling on the same
opportunity that strictly overlaps the baseline or post window, and reports
must say "stayed while incentives continued" rather than "remained after they
stopped" whenever one does. Both live fixtures pin this.

Minting a real cohort fixture: `incentives cohort --campaign <id> --record <dir>`
wraps the chain access, writes every read it made into `state.json` alongside
`merkl.json`, and emits an `expected.json` from the run.
`tests/cohort_recording.rs` pins that a recorded run replays to the identical
`output_hash`.

## Reward-row aggregation

`ethereum/duplicate_reward_rows` — Merkl returns one row per
`(recipient, reason)`, not one per recipient. One whale's 60% arriving as three
20% rows must aggregate to **one** participant at 60%, not five at 20%.
Measured on the live Euler HYBOND campaign the fix moved HHI from 0.14 to
**0.77** and addresses-to-half from 3 to **1**; on a Morpho supply campaign it
moved `recipients_total` from 380 to 352 and the top holder from an apparent
10%+8% to a real **18.1%**.

## Not yet covered

- A truncated reward set (`complete: false`) exercising `RewardSetIncomplete`.
- A campaign whose recipient is behind a forwarder, exercising
  `ForwardedPosition`.
- Morpho Blue as a *leverage* source: only Aave is wired as a `LeverageReader`,
  so a levered Morpho-only position currently reads as unmeasured rather than
  levered.
- Fixtures for `WindowAlignment` and `ComputationCadence`. Both classes are
  unit-tested against the real measured values from a live campaign, but neither
  has a committed campaign fixture — that needs frozen transfer logs for a
  recipient who moved mid-window.
- An I5 anchor fixture over *frozen logs*. The anchor's logic is covered by unit tests
  in `positions::anchor` (pass, missed transfer, exact-vs-tolerance, rebasing,
  underflow, vacuous-truth), and end to end against mainnet via
  `incentives anchor`, but no frozen transfer log lives in this suite yet.
- **Rebasing assets in verify mode.** `aEthUSDe` accrues interest with no
  `Transfer`, so *verify* mode still cannot rebuild it from logs and the anchor
  refuses it. Cohort mode no longer depends on logs for it (sampled reads,
  above); verify mode needs a share/index-based reconstruction.
- **Transfer-reconstruction cohort mode against a real campaign.** Both real
  cohort fixtures use sampled reads; the transfer path is still pinned only by
  the synthetic `ethereum/cohort_enter_and_exit`, because a real token-holding
  campaign's baseline-to-horizon log scan is far wider than verify mode needs.
- **Unsupported lending types in cohort mode.** `AAVE_BORROW`,
  `AAVE_NET_LENDING`, `AAVE_V4_*`, `EULER` and `DOLOMITE_*` are refused with a
  reason: no surveyed campaign names the debt token, and a net position needs
  both sides of one reserve.
- **A Morpho reader fixture over frozen market state.** `morpho_blue`'s
  decoding is unit-tested against a real mainnet position read at block
  26038254 (collateral, shares, market totals, oracle price and lltv all taken
  off chain), and the selector is unit-tested, but `FixtureChainAccess` serves
  `AccountState` directly rather than raw market calls — so no campaign fixture
  exercises the decode path end to end. The same gap applies to **reader
  selection**: because the harness short-circuits `leverage_reader_for`, a
  regression removing an entire adapter branch leaves every campaign fixture
  green. Verified by deleting the ERC-4626 branch and watching
  `ethereum/vault_share_position` still pass. Selection is covered by
  `adapters::selection_tests`, decode math by each adapter's own tests; closing
  the gap properly needs the harness to route through selection. The sampled
  cohort fixtures share it: they serve recorded `position` values, so the
  Morpho `role_assets` share conversion is covered by unit tests only.
- **Base in derive mode.** Morpho Blue ships to Base at the same address and
  cohort mode has measured a Base campaign live
  (`base/morpho_usde_collateral_retention_live`), but no derive-mode Base
  fixture exists yet. A run handed the wrong chain refuses rather than reading
  it, in derive and cohort mode alike: `base/wrong_chain_state_read` pins both,
  and the `incentives` CLI refuses to start a run whose `--chain` disagrees
  with the campaign's `computeChainId`.
