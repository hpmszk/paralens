# Contributing

1. Sign the [CLA](CLA.md) once. Contributions are accepted under AGPL-3.0-only,
   and the copyright holder may also license them commercially.
2. Branch from `main` and open a pull request against it. `main` only changes
   through pull requests that pass `ci-ok`.
3. Before you push:

   ```bash
   scripts/ci-local.sh
   ```

## What CI checks

| Job | Fails when |
| --- | --- |
| fmt | `cargo fmt` would change anything |
| clippy | any warning (`-D warnings`), or `Cargo.lock` is out of date |
| test | any test fails; tests must run offline |
| docs | any rustdoc warning, such as a broken intra-doc link |
| supply chain | a dependency has a security advisory, a license outside `deny.toml`'s list, or comes from outside crates.io |
| evaluation gate | the classifier gets wrong a labelled contract the baseline got right, or its precision drops |

The evaluation gate writes precision, coverage and every miss to the run's
summary page, and uploads the full report as an artifact.

## Changing the classifier

1. Change the rules in `crates/contract/classify` and bump `rules::VERSION`.
2. `cargo run -p paralens -- eval run` to see what moved.
3. If it is better, `cargo run -p paralens -- eval bless` and commit
   `eval/baseline.json` in the same PR, so the review shows the old and new predictions.

## Adding labels

See [`eval/README.md`](eval/README.md). Commit each label with its stored bytecode.

## Releasing

1. Bump `version` in `[workspace.package]` in `Cargo.toml`, merge the PR.
2. Tag the merge commit `vX.Y.Z` and push the tag. The release workflow reruns
   CI, builds the CLI for Linux and macOS, and publishes a GitHub release with checksums.

To test the release build without publishing, run the Release workflow by hand
from the Actions tab.

## Decisions

Anything that would be expensive to reverse gets a short record in
[`docs/adr/`](docs/adr/).
