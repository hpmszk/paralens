# Risk Intelligence

> **How close is this account to liquidation, and can someone other than the
> venue work it out?**

- **Crate:** `paralens-risk` (`crates/risk/`, depends only on `paralens-verify`).
  Pure and offline; `paralens risk` does the fetching.
- **State:** an experiment (ADR 0007, proposed). One venue: Hyperliquid.

## The rule that makes the result mean something

The venue's own liquidation price is a `Claimed` value whose authority type has
no values. It can be compared with a derived price and cannot be read into one;
trusting it does not compile.

Account state is taken on trust: position sizes, balances and mark prices come
from Hyperliquid, and every derived value's lineage says so. The experiment
tests the venue's *arithmetic and rules*, not its books.

## Rules

An account is liquidatable when the equity behind a position falls below its
maintenance margin. Maintenance is `notional * rate - deduction`, with
`rate = 1 / (2 * max leverage)` for the tier the notional falls in.

| Question | Answer | Source |
| --- | --- | --- |
| Which tier sets the liquidation price? | The one the position is in *at that price*, not now | Measured |
| What backs an isolated position? | Its own cash plus its unrealized PnL | Docs |
| What backs a cross position, standard account? | That exchange's own balance | Docs |
| What backs a cross position, unified account? | The whole balance of the collateral token, less isolated margin and less the maintenance of every cross position on every exchange that uses that token | Measured |
| What if the position's maximum leverage differs from its market's? | The position's own applies, at every size. Seen after a market's limit was cut, and on the HLP vaults (50x everywhere) | Measured |
| Portfolio margin? | Refused. Spot assets count as collateral there; not modelled | |

"Measured" rules are not in Hyperliquid's documentation as we read it. They
were found on a first set of accounts and then tested on a different one.

## Experiment 1: reproduce the reported figures (2026-12-26)

**Method.** The margin rules were fixed in commit `b629537`, before the test
accounts were read. The sample is 170 accounts active in 60 randomly chosen
markets, excluding every account used to find the rules. 158 held positions; 9
use portfolio margin and were refused.

| Reported figure | Compared | Same | Largest difference |
| --- | --- | --- | --- |
| Liquidation price, isolated | 1,523 | 1,523 | none |
| Liquidation price, cross, standard account | 632 | 632 | none |
| Liquidation price, cross, unified account | 465 | 387 | under 0.1% |
| Maintenance margin | 1,639 | 1,639 | none |
| Available after maintenance, unified account | 99 | 91 | under 1% |

"Same" means within 0.001%, or within the rounding of the reported number. It
includes the 485 positions for which both sides say there is no liquidation
price. 2,135 have one.

**The 78 that differ.** All belong to unified accounts, whose figures span every
exchange. The capture read the exchanges one after another over about two
seconds, while prices moved. Reading the 15 affected accounts again with all
requests sent together made 14 of them agree completely, and left the last one
within 0.01%. The CLI now reads them together.

**What this does not show.** The sample is of recently active accounts, not all
accounts. The agreement holds for one day's rules.

## Experiment 2: do the rules explain liquidations that happened?

**Method.** Find accounts that were liquidated, and rebuild each one's USDC
balance from deposits, withdrawals, fills, fees and funding alone. Use the
account only if the rebuilt balance ends at its real balance today. Then compare
the mark price Hyperliquid recorded for each liquidation with the price our
rules give. No reported liquidation price is involved.

Public history does not say whether a position was cross or isolated. Our price
assumes cross, with all the account's USDC behind it, so it is the *last
possible* one. An isolated position is liquidated earlier. A liquidation well
*past* the price would contradict the rules; one well *before* it proves nothing.

**Sample.** 44 liquidated accounts, none seen while the rules were being found.
20 histories were complete and reconciled. The other 24 were refused: 11 too
long for the API, 11 with positions still open, 1 with an unknown ledger entry,
and 1 that did not reconcile. The 20 gave 115 liquidations with one position
open, from 19 accounts. Another 50 had several positions open and 2 had no price;
both were skipped.

| Recorded mark compared with our price | Liquidations |
| --- | --- |
| More than 1% past it | 0 |
| 0.25% to 1% past it (at most 0.46%) | 3 |
| Within 0.25% | 93 |
| 0.25% to 1% before it | 3 |
| More than 1% before it | 16 |

The 93 come from 17 of the 19 accounts, so no single account carries the result,
though four accounts supply 73 of the 115 liquidations.

**The two worst cases came from the first set.** Of the 108 liquidations in the
accounts used while building the replay, two were well past the price: 5.6%
(a backstop liquidation) and 2.4%. Neither is explained yet.

**What this does not show.** This looks back at accounts already known to have
been liquidated. It does not measure false alarms: accounts that crossed the
price and were *not* liquidated. That needs a forward test (experiment 3). Old margin limits
are not published, so events are judged on today's.

## Experiment 3: call liquidations before they happen

The first two experiments look back. This one writes each call down before the
outcome is known, so it can be wrong in both directions.

**Method.** `paralens risk watch` finds accounts through the live trade stream,
follows those within 20% of liquidation, and re-values them every 2 seconds at
the venue's mark prices. The distance to liquidation is the equity left above
maintenance, as a share of position size. For each pool of collateral it logs:

- **alert**: the distance fell to 1%. Re-arms above 2%.
- **crossed**: at the latest mark, our rules say the account is liquidatable.
- **confirmed**: a fresh read of the account, taken after the crossing, still
  says so.
- then what happened: **liquidated**, taken from Hyperliquid's fill record, or
  **false alarm** if it was not within five minutes of being confirmed.

Hyperliquid's own liquidation price is never read. The log is append-only, and
restarts and gaps of over a minute without prices show in it.

**Pass bar, written on 2026-12-26 before any score was read.** Over 14 days:

| Measure | Bar |
| --- | --- |
| Liquidations with an alert beforehand | at least 100 |
| Share of liquidations of followed positions that had an alert | at least 90% |
| Share of confirmed crossings that were false alarms | at most 5% |

Missing the second or third bar without an explanation the rules can absorb
means the engine is not ready to sell as a warning.

**Pilot, 2026-12-26.** A shakedown, not a result. The last of the pilot runs took
one hour, with one restart, and followed up to 267 accounts:

| Measure | Count |
| --- | --- |
| Accounts that raised an alert | 13 |
| Alerts closed by the owner in time | 2 |
| Crossings called | 0 |
| Liquidations | 0 |

So the calls themselves are untested on live data; only the unit tests cover a
crossing, a confirmation and a false alarm. The pilots changed how accounts and
prices are read (requests, then the live stream). The thresholds, the grace
period and the pass bar are as first written. About 2% of requests were refused
at random, below the documented limit, most likely because the test machine
shares its IP address.

Whether 14 days bring 100 liquidations is not known. If they do not, the run
goes on until they do; the other two bars stay.

**What this will not show.** Only accounts seen trading on the main exchange or
`xyz` are followed. A new position on another exchange is noticed at the next
full read, which every crossing gets before it is judged.
Portfolio-margin accounts are refused. A price that jumps past the last 1%
between two readings gives no alert, and counts against the engine.

## Reproduce

```bash
paralens risk account 0x…                  # one account, live
paralens risk capture --out tmp/risk/a.json
paralens risk check tmp/risk/a.json        # offline
paralens risk liquidated tmp/risk/a.json --out-dir tmp/risk/histories
paralens risk replay tmp/risk/histories --capture tmp/risk/a.json   # offline
paralens risk watch --hours 1              # live; stop and restart freely
paralens risk score tmp/risk/watch         # offline, counts only
```

**Captures and `watch` logs join addresses to how close they are to
liquidation.** That is the information the
original problem is about. They belong in `tmp/`; never commit or publish one.
`tests/fixtures` holds eight real accounts with their addresses removed.
