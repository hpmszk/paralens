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
| `deployment/jared_ring_pairs` | deployment | [`0x356ffba4…e2a7d6`](https://etherscan.io/tx/0x356ffba4ae1b847bf3244d147c8496c2dac691e1198ae91eca46625be3e2a7d6) | Flagged Jared exploiter CREATE2-deploys 2 Ring pairs, zero value. Pins Overhaul #13: internal CREATE/CREATE2 → `ContractDeployment` (not `NonEconomic`) with `tx.to` set; actor = signer. |
| `interaction/jared_multipool_dust` | interaction | [`0x464c8431…6b09da`](https://etherscan.io/tx/0x464c8431499634cddc9c2aad20190448ba3a7ffb93d537089f154086cb6b09da) | Flagged Jared exploiter churns 44 pools, nets only dust (receive-only). Pins Overhaul #13: multi-venue receive-only call → `ContractInteraction` (not `NonEconomic`/`UnknownComplexFlow`); actor = signer. |

## Pending (known-gap) fixtures

Fixtures with `"pending": true` still run and must pass all global invariants,
but their classification mismatch is reported, not failed — they track a gap
until the engine closes it. Flip `pending` off in the same commit that fixes it.

_(none yet — e.g. REG-001 flash-loan `0x7d158375…` / RoundTripEnvelope belongs here)_
