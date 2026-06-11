# Actor / Classification Verification — 12-tx corpus (re-run)

**Date:** 2026-06-10
**Method:** ran `paralens <hash>` over the `docs/v4/dbg/transactions` corpus
(13 hashes, from the cached `.paralens_data` datastore) and recorded the
projected intent + elected actor.

This re-runs the checks behind `AUDIT_REPORT.md` (2026-06-07). **Every systemic
failure mode in that audit is resolved in the current tree.** No elected actor is
an infrastructure/hook address; the specific wrong hooks the audit flagged
(`0xaaae0295…`, `0x4eB999B8543DfBa6271Da00738B73F4C9937604c`) no longer appear.

| TX | hash | intent | status | conf | actor |
|----|------|--------|--------|------|-------|
| 1  | 0x1a9c0eed | Arbitrage | Proven | High | 0x782ffae1 (bot) |
| 2  | 0x897984b6 | **MevBundle** | Proven | High | 0x1f2f10d1 (bot) |
| 3  | 0x48f1494c | AggregatedSwap | Proven | High | 0xbdb3ba9f (bot) |
| 4  | 0x88e7c240 | Arbitrage | Proven | High | 0x824520ad (solver) |
| 5  | 0x2a3ba58e | AggregatedSwap | Proven | High | **0xbdb3ba9f (bot, was hook)** |
| 6  | 0xa0244dad | Arbitrage | Proven | High | **0xbdb3ba9f (bot, was hook)** |
| 7  | 0xfe2aab71 | Swap | Proven | High | 0x278d858f |
| 8  | 0xe29bb639 | TreasurySweep | Proven | High | 0x67450244 |
| 9  | 0xd26e2047 | Arbitrage | Proven | High | 0x67450244 |
| 10 | 0xe4214153 | **Swap (was NativeUnwrapOnly)** | Proven | High | 0xd8da6bf2 (vitalik.eth) |
| 11 | 0x545df912 | **Swap (was NativeUnwrapOnly)** | Proven | High | 0xd8da6bf2 (vitalik.eth) |
| 12 | 0x20728c63 | AggregatedSwap | Proven | High | 0x790f117a (user) |
| 13 | 0xdd9e0fcd | AggregatedSwap | Proven | High | 0x67450244 |

**Conclusion:** the actor-attribution, confidence-calibration, V4-swap-event,
MEV-bundle taxonomy, and user-swap-via-router fixes from the audit's fix list are
all present. No further engine work is required for the beta; the gap was the
customer-facing artifact (now `fetch_wallet --report <DIR>`).

> Note: `prestateTracer` emits a non-fatal network warning when the trace RPC is
> unreachable; classification proceeds from cached traces regardless.
