# Transaction Corpus — Index

The corpus is ParaLens's permanent, hermetic regression suite. Every fixture is a
real transaction we understand, frozen so that no future fix can silently regress
it. Runner: [`main.rs`](main.rs). Invariants: [`invariants.rs`](invariants.rs).
Workflow + rules: see [`/CLAUDE.md`](../../CLAUDE.md).

Run it: `cargo test --test corpus -- --nocapture` (no RPC / no env vars needed).

Each row is a directory under `tests/corpus/<category>/<id>/` holding `tx.json`,
`trace.json`, `expected.json`. Categories:
`exploit | mev | dex | lending | nft | bridge | liquidation | governance | treasury | unknown`.

| ID | Category | Tx | Why it matters |
|----|----------|----|----------------|
| `mev/0x48f1` | mev | [`0x48f1494c…52cf18`](https://etherscan.io/tx/0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18) | MEV 13-swap parallel rebalance. Pins multi-motif `AggregatedSwap` (not single-capture) + actor ≠ V4 hook. Migrated from the RPC-bound `#[ignore]` golden test. |

## Pending (known-gap) fixtures

Fixtures with `"pending": true` still run and must pass all global invariants,
but their classification mismatch is reported, not failed — they track a gap
until the engine closes it. Flip `pending` off in the same commit that fixes it.

_(none yet — e.g. REG-001 flash-loan `0x7d158375…` / RoundTripEnvelope belongs here)_
