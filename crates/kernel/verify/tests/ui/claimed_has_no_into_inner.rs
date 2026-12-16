// A claim must not be unwrappable: `into_inner` would let any caller launder an
// assertion into an ordinary value.
use paralens_verify::{Claimant, Claimed, ContentId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Issuer;
impl Claimant for Issuer {
    const NAME: &'static str = "issuer";
    type Authority = ();
}

fn main() {
    let claim = Claimed::<u32, Issuer>::new(1, ContentId::from_raw("blake3:x"));
    let _escaped = claim.into_inner();
}
