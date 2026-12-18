use paralens_txn::enrichment::ProtocolHints;

fn main() {
    let hints = ProtocolHints::default();
    let _ = hints.for_cosmetic_tags(paralens_txn::profile::CosmeticTagReader(()));
}
