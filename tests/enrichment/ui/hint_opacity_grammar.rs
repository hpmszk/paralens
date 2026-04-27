use paralens::enrichment::ProtocolHints;

fn main() {
    let hints = ProtocolHints::default();
    let _ = hints.for_cosmetic_tags(paralens::profile::CosmeticTagReader(()));
}
