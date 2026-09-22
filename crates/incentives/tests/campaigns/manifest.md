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

## Not yet covered

- A truncated reward set (`complete: false`) exercising `RewardSetIncomplete`.
- A campaign whose recipient is behind a forwarder, exercising
  `ForwardedPosition`.
- Morpho Blue as a *leverage* source: only Aave is wired as a `LeverageReader`,
  so a levered Morpho-only position currently reads as unmeasured rather than
  levered.
- A **live** full-window verify run. Reconstructing a campaign window means
  scanning its whole block range for `Transfer` logs, and public RPC tiers cap
  `eth_getLogs` hard — Alchemy's free tier at 10 blocks, QuickNode's discover
  plan at 5. Verify mode is proven hermetically and the reconstruction is proven
  live over short ranges via `incentives anchor`, but a real campaign window
  needs a wide-range provider. HyperSync, which the engine already depends on
  for bulk L0, is the natural source and is not yet wired into this crate.
- An I5 anchor fixture over *frozen logs*. The anchor's logic is covered by unit tests
  in `positions::anchor` (pass, missed transfer, exact-vs-tolerance, rebasing,
  underflow, vacuous-truth), and end to end against mainnet via
  `incentives anchor`, but no frozen transfer log lives in this suite yet.
- **Rebasing assets cannot be reconstructed from transfer logs at all.**
  `aEthUSDe` — the flagship campaign's own token — accrues interest with no
  `Transfer` event, so verify mode needs a share/index-based reconstruction for
  aTokens. The anchor detects and refuses this today rather than reporting a
  flat balance as fact.
