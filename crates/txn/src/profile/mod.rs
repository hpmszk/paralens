#[derive(Debug, Clone, Copy)]
pub struct CosmeticTagReader(());

const COSMETIC_TAG_READER: CosmeticTagReader = CosmeticTagReader(());

/// Token for [`crate::enrichment::ProtocolHints::for_cosmetic_tags`].
#[must_use]
pub fn cosmetic_tag_reader() -> CosmeticTagReader {
    COSMETIC_TAG_READER
}

#[cfg(test)]
mod tests {
    use crate::enrichment::ProtocolHints;
    use crate::profile::cosmetic_tag_reader;

    #[test]
    fn profile_can_read_cosmetic_tags() {
        let hints = ProtocolHints::default();
        assert!(hints.for_cosmetic_tags(cosmetic_tag_reader()).is_empty());
    }
}
