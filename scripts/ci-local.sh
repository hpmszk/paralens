#!/usr/bin/env bash
# Run the same checks as CI (.github/workflows/ci.yml), in the same order.
# cargo-deny is skipped with a note when it is not installed
# (install: cargo install --locked cargo-deny).
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }

step fmt
cargo fmt --all -- --check

step clippy
cargo clippy --workspace --all-targets --locked -- -D warnings

step test
cargo test --workspace --locked

step clients
(cd integrations/js && { [[ -d node_modules ]] || npm ci --ignore-scripts; } && npm test)
if python3 -c "import eth_account" 2>/dev/null; then
  (cd integrations/python && python3 -m unittest discover -s tests)
else
  echo "eth-account not installed; CI runs the Python client tests"
fi

step docs
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

step "supply chain"
if command -v cargo-deny >/dev/null 2>&1; then
  cargo deny check advisories bans licenses sources
else
  echo "cargo-deny not installed; CI will run it"
fi

step "evaluation gate"
cargo run --locked --release -q -p paralens -- eval run --summary /dev/null

printf '\n\033[1mAll checks passed.\033[0m\n'
