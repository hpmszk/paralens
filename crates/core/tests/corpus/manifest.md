# Transaction Corpus — Index

The corpus is ParaLens's permanent, hermetic regression suite. Every fixture is a
real transaction we understand, frozen so that no future fix can silently regress
it. Runner: [`main.rs`](main.rs). Invariants: [`invariants.rs`](invariants.rs).
Workflow + rules: see [`CONTRIBUTING.md`](../../../../CONTRIBUTING.md).

Run it: `cargo test -p paralens-core --test corpus -- --nocapture`
(no RPC / no env vars needed).

Each row is a directory under `tests/corpus/<category>/<id>/` holding `tx.json`,
`trace.json`, `expected.json`. Categories:
`exploit | mev | dex | lending | nft | bridge | liquidation | governance | treasury | unknown`.

| ID | Category | Tx | Why it matters |
|----|----------|----|----------------|
| `mev/0x48f1` | mev | [`0x48f1494c…52cf18`](https://etherscan.io/tx/0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18) | MEV 13-swap parallel rebalance. Pins multi-motif `AggregatedSwap` (not single-capture) + actor ≠ V4 hook. Migrated from the RPC-bound `#[ignore]` golden test. |
| `deployment/jared_ring_pairs` | deployment | [`0x356ffba4…e2a7d6`](https://etherscan.io/tx/0x356ffba4ae1b847bf3244d147c8496c2dac691e1198ae91eca46625be3e2a7d6) | Flagged Jared exploiter CREATE2-deploys 2 Ring pairs, zero value. Pins Overhaul #13: internal CREATE/CREATE2 → `ContractDeployment` (not `NonEconomic`) with `tx.to` set; actor = signer. |
| `interaction/jared_multipool_dust` | interaction | [`0x464c8431…6b09da`](https://etherscan.io/tx/0x464c8431499634cddc9c2aad20190448ba3a7ffb93d537089f154086cb6b09da) | Flagged Jared exploiter churns 44 pools, nets only dust (receive-only). Pins Overhaul #13: multi-venue receive-only call → `ContractInteraction` (not `NonEconomic`/`UnknownComplexFlow`); actor = signer. |
| `lending/morpho_borrow` | lending | [`0x4780e523…e85871`](https://etherscan.io/tx/0x4780e52302e99461b0ad8fd5c7f4a2ea282d93cc8ff7690857cde1bc78e85871) | Morpho Blue Borrow of 4000 USDC. Pins `Borrow` intent/motif + `MorphoActionRef` decode (market id from topic1, caller/onBehalf/receiver, assets). |
| `lending/morpho_withdraw` | lending | [`0x590cf9fb…99cc97`](https://etherscan.io/tx/0x590cf9fbae80df8522ec8840b0a41b559340a68732f10617bc2f36fc2799cc97) | Morpho Blue Withdraw. Pins `LendingWithdraw` + the Withdraw layout (unindexed caller in data word 0, assets in word 1). |
| `lending/morpho_repay` | lending | [`0x0ac1d1a6…f4bded`](https://etherscan.io/tx/0x0ac1d1a6f6bf45f66e52a44765a1e6c1020c2b04c4f05d63b644679676f4bded) | Morpho Blue Repay. Pins `Repay` intent/motif + event decode. |
| `lending/morpho_liquidate_in_batch` | lending | [`0xfd410887…a3d90f`](https://etherscan.io/tx/0xfd410887c7201f26514a663765ca782762810634120b12be114d8456c2a3d90f) | **Liquidation embedded in a Batch** — top-level intent is `Batch`, the `Liquidate` motif + Morpho `Liquidate` event (repaid/seized/badDebt) live inside. Pins the "liquidations show 0% by category" fix; the wedge signal for liquidation forensics. |
| `lending/morpho_reverted_liquidate` | lending | synthetic | Reverted Morpho Blue `liquidate()` calldata with no logs. Pins `TransactionReverted` plus the reverted-liquidation market fact decoded from calldata. This is the failed-clearing attribution path protocol forensics needs. |
| `lending/morpho_batch_supply` | lending | [`0x1f1029eb…774ec3`](https://etherscan.io/tx/0x1f1029eb2f1a9023cf57fc253eba02e1a1d713bf4c71392667b16d2faf774ec3) | A single Morpho Supply (deposit + same-actor funding transfer) that once degraded to `Batch`. Now `LendingDeposit` — pins the asset-less-event actor-binding fix. |
| `lending/metamorpho_deposit` | lending | [`0xd9607370…778d2a`](https://etherscan.io/tx/0xd9607370dbbf1c401db06cc5a76b6d2c261e666084917a5ea0b36ad378778d2a) | MetaMorpho deposit into steakUSDC: the ERC-4626 vault supplies Blue `on_behalf = the vault`. Supply-on-behalf (funder != beneficiary) → one `LendingDeposit` via shared-pool counterparty. Pins vault attribution + the first vault fixture. |
| `lending/morpho_supply_dai` | lending | [`0x08aefaaf…d1d080`](https://etherscan.io/tx/0x08aefaafb659a540bca620022a0f2084940049a177b2f10420cc0f3a40d1d080) | Plain Morpho Blue Supply of DAI (caller == onBehalf). Pins the asset-less lending event: the `LendingDeposit` actor must bind from onBehalf even though `Supply` carries no asset field. Was `Batch` before the fix. |
| `lending/morpho_supply_on_behalf` | lending | [`0x063d0ebd…c673c7`](https://etherscan.io/tx/0x063d0ebd4e21ca1241320ad26e40e0db72f6eae7124ecfa476b5ec46c7c673c7) | Morpho Blue supply-on-behalf: caller/signer funds the transfer, `onBehalf` beneficiary differs, so deposit actor != transfer actor. Pins the counterparty relaxation in `rule_lending_deposit_with_transfers`. Was `Batch` before the fix. |
| `lending/base_morpho_deposit` | lending | [`0x08fe3658…bfe8c9`](https://basescan.org/tx/0x08fe36589c28fdb2f7a782cef2a28b7a62464ce9cdb799cde96e422067bfe8c9) | **First Base (chain_id 8453) fixture.** Morpho Blue USDC supply via an ERC-4337 UserOp (`handleOps`, actor smart-account ≠ signer). Pins the multi-chain plumbing: Morpho Blue resolves at High confidence from its Base registry entry (same CREATE2 singleton as mainnet) and L6 prices Base-native USDC via the `KnownStableUsd` peg. |
| `lending/morpho_leverage_loop` | lending | [`0x4dfafb88…826f63`](https://etherscan.io/tx/0x4dfafb88da3ff2e9d2a9c28158e01799f17a91aac9918a2402c4a188b1826f63) | **The leverage loop in one transaction** — supply 0.20296784 cbBTC, borrow 9,202.30 USDC, same actor, same market → `LeveragedPositionOpen`. Pins the gross/net split and the fix that made it representable: a leveraged open used to emit one opaque `LeveragedPosition` delta, a kind with no `position_side` that the wallet ledger skips, so the shape this product exists to measure produced **no** position accounting at all. Now emits both a `LendingPosition` and a `DebtPosition`. |
| `lending/aave_v3_supply_weth` | lending | [`0x249b1da3…089172`](https://etherscan.io/tx/0x249b1da3b012fcfc9718bb2c04dedff76e1834dde71c94e3696b0e9593089172) | **First Aave V3 fixture.** 1.27 WETH supplied via the WETH gateway. Pins the typed `AaveActionRef` path: amount from the `Supply` event's data word 1 (word 0 is the acting user), reserve from topic1, venue = the emitting pool so Core/Prime/Horizon never collapse. A gateway-routed deposit carries ETH, WETH *and* aWETH edges — which is why the quantity must come from the event rather than from edge matching. |
| `lending/aave_v3_borrow` | lending | [`0x2cf37de7…60d33b`](https://etherscan.io/tx/0x2cf37de7b7a0003d4224db95525d3efeadc078e190509c1c65327d1c1d60d33b) | Aave V3 borrow of 1,000 USDC. The **one** fixture where the generic `attach_quantities` path fires (measured: 1 of 10 lending deltas), which is how it caught the venue bug — `apply_totals` skipped any delta whose quantities were already filled, so this debt arrived with `venue=None` and would have been keyed under `B256::ZERO` alongside every other venue-less position. Venue and quantity are now assigned independently. |

## Pending (known-gap) fixtures

Fixtures with `"pending": true` still run and must pass all global invariants,
but their classification mismatch is reported, not failed — they track a gap
until the engine closes it. Flip `pending` off in the same commit that fixes it.

_(none yet — e.g. REG-001 flash-loan `0x7d158375…` / RoundTripEnvelope belongs here)_


## Position quantities

Every Morpho fixture now pins the **signed position quantity** its transaction
produces, via `position_asset_net` / `position_debt_net` (keyed by
`PositionKind`, in the asset's base units) and `position_venue` (the Morpho
market id). Dump them while writing a new fixture with:

```bash
CORPUS_DUMP_POSITIONS=1 cargo test -p paralens-core --test corpus -- --nocapture
```

These assertions exist because L6 previously emitted position deltas with **no
quantities at all** — the fields were declared and never written, so the whole
lending surface reached downstream consumers saying only *that* a position moved.
They pin two things that would otherwise fail silently:

* **The sign convention.** Quantities are signed from the *position's*
  perspective, not the wallet's: a supply is positive even though the actor's
  balance fell. An inverted sign produces entirely plausible numbers, so
  `morpho_withdraw` (`-71869000000`) and `morpho_repay` (`-1460531`) pin the
  negative direction explicitly.
* **The venue.** Morpho's events name a market but no token, so quantities are
  recovered by pairing each decoded action against the transfer that realized
  it. `position_venue` pins the market that pairing resolved. Aave names both
  the reserve and the amount, so its quantities come straight from the event and
  the venue is the emitting pool — Core, Prime and Horizon are different
  positions and must not share a balance.
* **Why typed protocol passes exist at all.** A lending motif is proven from its
  event, which usually lands in a scope of its own while the value moves in
  sibling `LinearTransfer` motifs elsewhere. `attach_quantities` sums edges on
  motifs in the delta's *own* scope, so it usually has nothing to add — measured
  across this corpus it fires on **1 of 10** lending deltas (`aave_v3_borrow`).
  It is correct where it fires and never overwrites; the typed Morpho and Aave
  passes are what make lending quantities work.
