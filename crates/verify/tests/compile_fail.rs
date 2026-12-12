//! Compile-fail tests for the kernel's trust boundary.
//!
//! "A claim cannot become an input without its claimant's authority" is only
//! worth saying if it is a type error. Each case here must fail to compile; if
//! one starts compiling, the boundary has been breached and this test fails.
//! Product crates keep their own cases for their own claimants.

#[test]
fn trust_boundary_holds() {
    trybuild::TestCases::new().compile_fail("tests/ui/*.rs");
}
