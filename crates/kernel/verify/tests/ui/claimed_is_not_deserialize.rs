// A claim must not be readable back from JSON, or a stored claim could be
// round-tripped into something that looks derived.
use paralens_verify::{Claimant, Claimed};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Issuer;
impl Claimant for Issuer {
    const NAME: &'static str = "issuer";
    type Authority = ();
}

fn main() {
    let _claim: Claimed<u32, Issuer> =
        serde_json::from_str(r#"{"value":1,"source":"blake3:x"}"#).unwrap();
}
