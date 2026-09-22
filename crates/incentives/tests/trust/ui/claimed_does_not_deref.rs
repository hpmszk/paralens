// A claim must not deref to its inner value, or arithmetic on it would silently
// treat Merkl's assertion as a derived quantity.
use paralens_incentives::determinism::ContentId;
use paralens_incentives::trust::Claimed;

fn takes_number(_value: u32) {}

fn main() {
    let claim = Claimed::new(1u32, ContentId::from_raw("blake3:x"));
    takes_number(*claim);
}
