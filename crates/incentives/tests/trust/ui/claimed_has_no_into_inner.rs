// A claim must not be unwrappable: `into_inner` would let any caller launder a
// Merkl assertion into an ordinary value.
use paralens_incentives::determinism::ContentId;
use paralens_incentives::trust::Claimed;

fn main() {
    let claim = Claimed::new(1u32, ContentId::from_raw("blake3:x"));
    let _escaped = claim.into_inner();
}
