//! Layer 4 — Formal invariant test framework.
//!
//! Validates deterministic decomposition of transaction-level balance changes into atomic
//! economic primitives. Run with: `cargo test --features invariant_tests`

#[cfg(feature = "invariant_tests")]
mod common;
#[cfg(feature = "invariant_tests")]
mod invariants;

#[cfg(not(feature = "invariant_tests"))]
#[test]
fn invariant_tests_require_feature() {
    eprintln!("Layer 4 invariant tests are disabled. Run: cargo test --features invariant_tests");
}
