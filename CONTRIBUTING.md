# Contributing to ParaLens

Thanks for your interest. The most valuable contribution to this project is a
**transaction the engine gets wrong**, committed as a fixture.

## Getting set up

```bash
git clone https://github.com/MatheeshaMe/paralens.git
cd paralens
cargo test --workspace
```

The corpus needs no credentials. Only live analysis does — copy `.env.example`
to `.env` and set a `debug_traceTransaction`-capable archive endpoint
(`TRACE_RPC_URL` or `QUICKNODE_RPC_URL`). Standard `eth_*` URLs will not work.

## The one hard rule: the corpus only grows

> Every new transaction type you classify, and every misclassification you fix,
> **must** land a fixture under `crates/core/tests/corpus/` in the same change.

Never delete or weaken a fixture, or relax an enforced invariant, to make new
work pass. Either fix the engine, or mark the fixture `"pending": true`.

This is how the engine's accuracy compounds: knowledge from each investigation
becomes permanent, and a later change cannot silently regress an earlier fix.

## Adding a transaction

1. **Run it.**

   ```bash
   cargo run --bin paralens -- <tx_hash>
   ```

2. **Diagnose** the misclassification — wrong intent or motif, bad attribution,
   a dropped movement, a broken invariant.

3. **Fix it in the owning layer.** Reconstruction bugs belong in L0, graph bugs
   in L2, naming in L4/L5. Resist fixing an upstream bug downstream.

4. **Mint the fixture** from the now-correct run:

   ```bash
   cargo run --bin paralens -- --dump-fixture crates/core/tests/corpus/<category>/<id> <tx_hash>
   ```

   This writes `tx.json`, `trace.json`, and a pre-filled `expected.json`.

5. **Review `expected.json`.** Only `tx_hash`, `chain`, and `intent_kind` are
   required. Trim `primary_motifs` to the kinds that actually matter and write
   `notes` explaining why the fixture exists — the bug it pins. Keep expectations
   **targeted** so benign refactors don't churn them.

   ```json
   {
     "tx_hash": "0x…",
     "chain": "ethereum",
     "category": "mev",
     "intent_kind": "AggregatedSwap",
     "primary_motifs": ["ProtocolSwap", "ProtocolMultiHopExchange"],
     "actor_ne_signer": true,
     "flagged_actor": false,
     "pending": false,
     "notes": "why this fixture exists / the bug it pins"
   }
   ```

6. **Add a row** to `crates/core/tests/corpus/manifest.md`.

7. **Verify.** The new fixture *and every prior one* must be green:

   ```bash
   cargo test -p paralens-core --test corpus
   cargo test --workspace
   ```

Commit the fixture and the engine fix together.

### Transactions we understand but can't classify yet

Commit them with `"pending": true`. Global invariants still guard them, the gap
is tracked in the manifest, and the commit that closes the gap flips the flag
off. This is preferred over leaving a known bug undocumented.

## Where tests go

- **Layer-isolated unit tests** go in the owning crate, organized by layer:
  `crates/core/tests/{l2_tvfg,l3_scope,l4_motif,l5_composition,…}`. Each is its
  own `[[test]]` target with a `common.rs` of builders.
- **Whole-transaction behavior** goes in the corpus.
- **Wallet-layer tests** go under `crates/wallet/tests/`.

Do not reorganize the test tree by protocol.

Global invariants and the per-layer test spec are documented in
[`crates/core/tests/docs/L3_TESTING.md`](crates/core/tests/docs/L3_TESTING.md).
Invariants may be tightened, never loosened.

## Pull requests

- Keep the workspace building and `cargo test --workspace` green.
- Run `cargo fmt` and keep `cargo clippy` clean for code you touch.
- Match the surrounding style — comment density, naming, and idiom.
- One logical change per PR. A fixture plus its engine fix is one change.

## Adding protocol semantics

Protocol knowledge lives in `crates/core/src/registry/ethereum_v1.yaml`, not in
Rust match arms. Prefer extending the registry over special-casing an address in
the pipeline.

## Reporting bugs

Open an issue with the transaction hash, the chain, what the engine said, and
what you expected. A tx hash alone is already a useful bug report — it is
reproducible by anyone with an archive endpoint.

## Security

Do not open a public issue for a vulnerability that could be used against a
deployed instance. Report it privately through GitHub's security advisory form
on the repository.

## License

ParaLens is dual-licensed under the AGPL-3.0 and a commercial license (see
[COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md)). To keep that possible, every
contributor must agree to the [Contributor License Agreement](CLA.md): add the
agreement line from `CLA.md` to the description of your first pull request. You
keep the copyright in your work; the CLA lets the maintainer license it under
both the AGPL-3.0 and commercial terms.
