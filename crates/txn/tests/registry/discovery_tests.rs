use paralens_txn::registry::{
    DiscoveryCache, RegistryConfidence, RegistryMatchKind, RegistryResolverImpl,
};

use crate::common::{addr, b256, sample_snapshot};

#[test]
fn discovers_factory_child_when_codehash_matches() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let mut cache = DiscoveryCache::new(&resolver);

    let evidence = cache.discover_contract(1, addr(0x44), Some(addr(0xf1)), Some(b256(0x96)), 50);

    assert_eq!(evidence.len(), 1);
    assert_eq!(
        evidence[0].matched_on,
        RegistryMatchKind::FactoryDerived { factory: 6 }
    );
    assert_eq!(evidence[0].confidence, RegistryConfidence::High);
    assert_eq!(cache.cached().len(), 1);
}

#[test]
fn discovers_codehash_fingerprint_without_factory() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let mut cache = DiscoveryCache::new(&resolver);

    let evidence = cache.discover_contract(1, addr(0x45), None, Some(b256(0x96)), 50);

    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].matched_on, RegistryMatchKind::CodeHash);
    assert_eq!(evidence[0].confidence, RegistryConfidence::Medium);
}
