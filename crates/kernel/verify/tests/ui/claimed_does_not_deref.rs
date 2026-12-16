// A claim must not deref to its inner value, or arithmetic on it would silently
// treat an assertion as a derived quantity.
use paralens_verify::{Claimant, Claimed, ContentId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Issuer;
impl Claimant for Issuer {
    const NAME: &'static str = "issuer";
    type Authority = ();
}

fn takes_number(_value: u32) {}

fn main() {
    let claim = Claimed::<u32, Issuer>::new(1, ContentId::from_raw("blake3:x"));
    takes_number(*claim);
}
