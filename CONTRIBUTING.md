# Contributing

1. Sign the [CLA](CLA.md) once. Contributions are accepted under AGPL-3.0-only, and the copyright holder may also license them commercially.
2. Branch from `main` and open a pull request against it.
3. Before you push, run:

   ```bash
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

4. Keep tests offline. A test that needs the network or credentials must be skipped when they are absent.

Earlier projects live on `archive/*` branches and are not maintained. Open an issue before reviving any of them.
