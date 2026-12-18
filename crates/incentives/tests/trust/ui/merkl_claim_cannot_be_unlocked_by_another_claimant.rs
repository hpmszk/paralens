// A second crate cannot add its own way in: it may define its own claimant with
// an authority anyone can build, but that unlocks only its own claims. A Merkl
// claim still demands `ModeToken<Derive>`.
use paralens_incentives::determinism::ContentId;
use paralens_incentives::trust::{Claimant, Claimed};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mine;
impl Claimant for Mine {
    const NAME: &'static str = "mine";
    type Authority = ();
}

fn main() {
    let claim = Claimed::new(1u32, ContentId::from_raw("blake3:x"));
    let _derived = claim.trust(&());
}
