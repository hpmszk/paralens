// The load-bearing case: a claim is unlocked only by the authority its claimant
// names. Any other capability, however official it looks, is refused.
use paralens_verify::{Claimant, Claimed, ContentId};

pub struct DeriveToken(());
pub struct VerifyToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Distributor;
impl Claimant for Distributor {
    const NAME: &'static str = "distributor";
    type Authority = DeriveToken;
}

fn main() {
    let claim = Claimed::<u32, Distributor>::new(1, ContentId::from_raw("blake3:x"));
    let _derived = claim.trust(&VerifyToken);
}
