// The load-bearing case: verify mode may not turn a claim into an input.
// `Verify` does not implement `TrustsMerkl`, so this must not compile.
use paralens_incentives::determinism::ContentId;
use paralens_incentives::trust::{Claimed, ModeToken, Verify};

fn main() {
    let claim = Claimed::new(1u32, ContentId::from_raw("blake3:x"));
    let token = ModeToken::<Verify>::new();
    let _derived = claim.trust(&token);
}
