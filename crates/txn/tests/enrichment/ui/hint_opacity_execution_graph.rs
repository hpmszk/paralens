use paralens_txn::enrichment::ProtocolHints;

struct FakeAccess;

fn main() {
    let hints = ProtocolHints::default();
    let _ = hints.for_cosmetic_tags(FakeAccess);
}
