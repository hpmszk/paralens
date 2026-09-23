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
- **Rebasing assets cannot be reconstructed from transfer logs at all.**
  `aEthUSDe` — the flagship campaign's own token — accrues interest with no
  `Transfer` event, so verify mode needs a share/index-based reconstruction for
  aTokens. The anchor detects and refuses this today rather than reporting a
  flat balance as fact.
- **Cohort windows against real data.** `CohortWindows` (baseline / campaign /
  post) and `WindowComparison` are unit-tested, but no fixture yet commits the
  frozen per-recipient balances needed to compute a *changed versus baseline*
  figure end to end. Until one does, the crate can express the comparison but
  has not demonstrated it on a campaign.
