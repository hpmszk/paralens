// The load-bearing case: verify mode may not turn a Merkl claim into an input.
// Merkl's authority is `ModeToken<Derive>`, so a verify-mode token is refused.
use paralens_incentives::determinism::ContentId;
use paralens_incentives::trust::{Claimed, ModeToken, Verify};

fn main() {
    let claim = Claimed::new(1u32, ContentId::from_raw("blake3:x"));
    let token = ModeToken::<Verify>::new();
    let _derived = claim.trust(&token);
}
