//! Compile-fail tests for the trust boundary.
//!
//! The claim that a Merkl number cannot reach verify-mode derivation is only
//! worth making if it is a type error rather than a review comment. These cases
//! are what turn it into one — if any of them starts compiling, the boundary has
//! been breached and this test fails.

#[test]
fn trust_boundary_holds() {
    trybuild::TestCases::new().compile_fail("tests/trust/ui/*.rs");
}
