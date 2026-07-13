#[test]
fn protocol_hints_are_opaque_outside_profile() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/enrichment/ui/*.rs");
}
