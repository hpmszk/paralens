use paralens_txn::reconstruction::AssetId;
use paralens_txn::registry::{
    ContractRole, RegistryConfidence, RegistryMatchKind, RegistryResolver, RegistryResolverImpl,
};

use crate::common::{addr, b256, frame, log, sample_snapshot};

#[test]
fn resolves_contract_by_address_and_block_range() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_contract(1, addr(0xba), 50);
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].matched_on, RegistryMatchKind::ContractAddress);
    assert_eq!(evidence[0].confidence, RegistryConfidence::High);

    assert!(resolver.resolve_contract(1, addr(0xba), 9).is_empty());
    assert!(resolver.resolve_contract(1, addr(0x7a), 201).is_empty());
}

#[test]
fn resolves_event_topic_and_emitter_role() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_event(1, &log(addr(0xba), b256(0x0d)), 50);

    assert!(evidence
        .iter()
        .any(|item| item.matched_on == RegistryMatchKind::EventTopic
            && item.confidence == RegistryConfidence::Medium));
    assert!(evidence.iter().any(|item| {
        item.matched_on
            == RegistryMatchKind::EventTopicAndEmitterRole {
                role: ContractRole::Vault,
            }
            && item.confidence == RegistryConfidence::High
    }));
}

#[test]
fn event_topic_without_registered_emitter_stays_medium() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_event(1, &log(addr(0xee), b256(0x0d)), 50);

    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].matched_on, RegistryMatchKind::EventTopic);
    assert_eq!(evidence[0].confidence, RegistryConfidence::Medium);
}

#[test]
fn resolves_selector_with_target_role_upgrade() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_selector(1, &frame(addr(0x7a), [0x38, 0xed, 0x17, 0x39]), 50);

    assert!(evidence.iter().any(
        |item| item.matched_on == RegistryMatchKind::FunctionSelector
            && item.confidence == RegistryConfidence::Low
    ));
    assert!(evidence.iter().any(
        |item| item.matched_on == RegistryMatchKind::FunctionSelector
            && item.confidence == RegistryConfidence::Medium
    ));
}

#[test]
fn resolves_asset_relations() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_asset(1, AssetId::NativeEth, 50);

    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].matched_on, RegistryMatchKind::AssetRelation);
    assert_eq!(evidence[0].confidence, RegistryConfidence::High);
}

#[test]
fn resolves_pool_composition_from_factory_event() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let evidence = resolver.resolve_pool_composition_event(1, &log(addr(0xf1), b256(0xaa)), 50);

    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].matched_on, RegistryMatchKind::PoolComposition);
    assert_eq!(evidence[0].confidence, RegistryConfidence::High);
}
