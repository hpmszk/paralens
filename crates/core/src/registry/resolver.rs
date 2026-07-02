//! Pure in-memory registry resolver.

use std::collections::BTreeMap;

use alloy_primitives::{Address, B256};

use crate::reconstruction::attribution::{AttributedLog, ExecutionFrame};
use crate::reconstruction::AssetId;
use crate::registry::types::{
    AssetRelation, AssetRelationKind, BridgeEntry, CodeHashFingerprint, ContractEntry,
    ContractRole, EntryPointEntry, EventEntry, EventFieldSchema, EventSemantic, FactoryEntry,
    ProtocolCapability, RegistryConfidence, RegistryEntryId, RegistryEvidenceRef,
    RegistryMatchKind, RegistrySnapshot, SelectorEntry, SelectorSemantic,
};

/// Pure registry resolver interface used by L4 semantic detectors.
///
/// `Send + Sync` so `&dyn RegistryResolver` can be held across `.await` points
/// (e.g. price-snapshot fetches in `economic_valuation`). This lets the engine
/// run inside multi-threaded async servers like the Axum transaction API, whose
/// handler futures must be `Send`. All resolvers are immutable data, so this is
/// a no-op for existing implementors.
pub trait RegistryResolver: Send + Sync {
    /// Resolve a known contract address at a block.
    fn resolve_contract(
        &self,
        chain_id: u64,
        address: Address,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef>;

    /// Resolve a log topic and optionally upgrade by emitter role.
    fn resolve_event(
        &self,
        chain_id: u64,
        log: &AttributedLog,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef>;

    /// Resolve a call selector and optionally upgrade by target role.
    fn resolve_selector(
        &self,
        chain_id: u64,
        frame: &ExecutionFrame,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef>;

    /// Resolve registry asset relations at a block.
    fn resolve_asset(
        &self,
        chain_id: u64,
        asset_id: AssetId,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef>;

    /// Resolve a factory-derived child contract.
    fn resolve_factory_child(
        &self,
        chain_id: u64,
        parent: Address,
        child: Address,
        codehash: Option<B256>,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef>;

    /// Resolve a factory pool-creation log into pool-composition evidence.
    fn resolve_pool_composition_event(
        &self,
        _chain_id: u64,
        _log: &AttributedLog,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }

    /// Return the event semantic for a registry evidence reference, when known.
    fn event_semantic(&self, _evidence: &RegistryEvidenceRef) -> Option<EventSemantic> {
        None
    }

    /// Return the event field schema for a registry evidence reference, when known.
    fn event_field_schema(&self, _evidence: &RegistryEvidenceRef) -> Option<&EventFieldSchema> {
        None
    }

    /// Return the selector semantic for a registry evidence reference, when known.
    fn selector_semantic(&self, _evidence: &RegistryEvidenceRef) -> Option<SelectorSemantic> {
        None
    }

    /// Return the contract role for a registry evidence reference, when known.
    fn contract_role(&self, _evidence: &RegistryEvidenceRef) -> Option<ContractRole> {
        None
    }

    /// Return the asset relation kind for a registry evidence reference, when known.
    fn asset_relation_kind(&self, _evidence: &RegistryEvidenceRef) -> Option<AssetRelationKind> {
        None
    }

    /// Return the controller contract for an asset relation evidence reference, when known.
    fn asset_relation_controller(&self, _evidence: &RegistryEvidenceRef) -> Option<Address> {
        None
    }

    /// Return the underlying asset keys (addresses, `native:<chain>`, or `usd`)
    /// for an asset relation evidence reference, when known. Used by the
    /// valuation layer to derive a derivative's price from its underlying.
    fn asset_relation_underlying(&self, _evidence: &RegistryEvidenceRef) -> Vec<String> {
        Vec::new()
    }

    /// Return the protocol id for a registry evidence reference, when known.
    fn protocol(&self, _evidence: &RegistryEvidenceRef) -> Option<String> {
        None
    }

    /// Return protocol capabilities for a protocol id.
    fn protocol_capabilities(&self, _protocol: &str) -> Vec<ProtocolCapability> {
        Vec::new()
    }
}

/// Indexed immutable registry snapshot.
#[derive(Debug, Clone)]
pub struct RegistryResolverImpl {
    snapshot: RegistrySnapshot,
    contracts_by_address: BTreeMap<(u64, Address), Vec<usize>>,
    events_by_topic: BTreeMap<B256, Vec<usize>>,
    selectors_by_selector: BTreeMap<[u8; 4], Vec<usize>>,
    asset_relations_by_asset: BTreeMap<(u64, String), Vec<usize>>,
    factories_by_address: BTreeMap<(u64, Address), usize>,
    factories_by_pool_created_topic: BTreeMap<(u64, B256), Vec<usize>>,
    fingerprints_by_codehash: BTreeMap<B256, Vec<usize>>,
    aa_entrypoints_by_address: BTreeMap<(u64, Address), usize>,
}

impl RegistryResolverImpl {
    /// Build deterministic in-memory indices for a snapshot.
    #[must_use]
    pub fn new(snapshot: RegistrySnapshot) -> Self {
        let mut resolver = Self {
            snapshot,
            contracts_by_address: BTreeMap::new(),
            events_by_topic: BTreeMap::new(),
            selectors_by_selector: BTreeMap::new(),
            asset_relations_by_asset: BTreeMap::new(),
            factories_by_address: BTreeMap::new(),
            factories_by_pool_created_topic: BTreeMap::new(),
            fingerprints_by_codehash: BTreeMap::new(),
            aa_entrypoints_by_address: BTreeMap::new(),
        };
        resolver.rebuild_indices();
        resolver
    }

    /// Access the immutable snapshot behind this resolver.
    #[must_use]
    pub fn snapshot(&self) -> &RegistrySnapshot {
        &self.snapshot
    }

    /// Resolve a codehash fingerprint directly.
    #[must_use]
    pub fn resolve_codehash(&self, codehash: B256, at_block: u64) -> Vec<RegistryEvidenceRef> {
        self.fingerprints_by_codehash
            .get(&codehash)
            .into_iter()
            .flat_map(|indices| indices.iter())
            .map(|index| {
                let entry = &self.snapshot.fingerprints[*index];
                RegistryEvidenceRef {
                    entry: entry.id,
                    matched_on: RegistryMatchKind::CodeHash,
                    source: entry.source.clone(),
                    confidence: entry.confidence.clone(),
                    valid_at: at_block,
                }
            })
            .collect()
    }

    /// Look up a contract entry by registry id.
    #[must_use]
    pub fn contract_by_id(&self, id: RegistryEntryId) -> Option<&ContractEntry> {
        self.snapshot.contracts.iter().find(|entry| entry.id == id)
    }

    /// Every registered contract belonging to `protocol` on `chain_id`. This is
    /// the "protocol = contract set" lookup: the reverse of the point lookups,
    /// used by the protocol-intelligence layer to materialize a protocol's
    /// contract set (e.g. `contracts_by_protocol(1, "morpho_blue")`).
    #[must_use]
    pub fn contracts_by_protocol(&self, chain_id: u64, protocol: &str) -> Vec<&ContractEntry> {
        self.snapshot
            .contracts
            .iter()
            .filter(|entry| entry.chain_id == chain_id && entry.protocol.as_str() == protocol)
            .collect()
    }

    fn rebuild_indices(&mut self) {
        for (index, entry) in self.snapshot.contracts.iter().enumerate() {
            self.contracts_by_address
                .entry((entry.chain_id, entry.address))
                .or_default()
                .push(index);
        }
        for (index, entry) in self.snapshot.events.iter().enumerate() {
            self.events_by_topic
                .entry(entry.topic0)
                .or_default()
                .push(index);
        }
        for (index, entry) in self.snapshot.selectors.iter().enumerate() {
            self.selectors_by_selector
                .entry(entry.selector)
                .or_default()
                .push(index);
        }
        for (index, entry) in self.snapshot.asset_relations.iter().enumerate() {
            self.asset_relations_by_asset
                .entry((entry.chain_id, entry.asset.clone()))
                .or_default()
                .push(index);
        }
        for (index, entry) in self.snapshot.factories.iter().enumerate() {
            self.factories_by_address
                .insert((entry.chain_id, entry.factory), index);
            if let Some(topic) = entry.pool_created_event {
                self.factories_by_pool_created_topic
                    .entry((entry.chain_id, topic))
                    .or_default()
                    .push(index);
            }
        }
        for (index, entry) in self.snapshot.fingerprints.iter().enumerate() {
            self.fingerprints_by_codehash
                .entry(entry.codehash)
                .or_default()
                .push(index);
        }
        for (index, entry) in self.snapshot.aa_entrypoints.iter().enumerate() {
            self.aa_entrypoints_by_address
                .insert((entry.chain_id, entry.address), index);
        }
    }

    fn contract_role_for_evidence(&self, evidence: &RegistryEvidenceRef) -> Option<ContractRole> {
        self.contract_by_id(evidence.entry)
            .map(|entry| entry.role.clone())
    }
}

impl RegistryResolver for RegistryResolverImpl {
    fn resolve_contract(
        &self,
        chain_id: u64,
        address: Address,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        self.contracts_by_address
            .get(&(chain_id, address))
            .into_iter()
            .flat_map(|indices| indices.iter())
            .filter_map(|index| {
                let entry = &self.snapshot.contracts[*index];
                is_valid_at(entry.valid_from_block, entry.valid_to_block, at_block).then(|| {
                    RegistryEvidenceRef {
                        entry: entry.id,
                        matched_on: RegistryMatchKind::ContractAddress,
                        source: entry.source.clone(),
                        confidence: entry.confidence.clone(),
                        valid_at: at_block,
                    }
                })
            })
            .collect()
    }

    fn resolve_event(
        &self,
        chain_id: u64,
        log: &AttributedLog,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        let Some(topic0) = log.topics.first().copied() else {
            return Vec::new();
        };

        let mut evidence = Vec::new();
        for index in self.events_by_topic.get(&topic0).into_iter().flatten() {
            let entry = &self.snapshot.events[*index];
            evidence.push(event_evidence(
                entry,
                RegistryMatchKind::EventTopic,
                RegistryConfidence::Medium,
                at_block,
            ));

            if entry.valid_emitter_roles.is_empty() {
                continue;
            }

            let emitter_evidence = self.resolve_contract(chain_id, log.address, at_block);
            for role in emitter_evidence
                .iter()
                .filter_map(|contract_evidence| self.contract_role_for_evidence(contract_evidence))
                .filter(|role| entry.valid_emitter_roles.contains(role))
            {
                evidence.push(event_evidence(
                    entry,
                    RegistryMatchKind::EventTopicAndEmitterRole { role },
                    RegistryConfidence::High,
                    at_block,
                ));
            }
        }
        evidence.sort();
        evidence.dedup();
        evidence
    }

    fn resolve_selector(
        &self,
        chain_id: u64,
        frame: &ExecutionFrame,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        let Some(selector) = frame.sighash else {
            return Vec::new();
        };

        let mut evidence = Vec::new();
        for index in self
            .selectors_by_selector
            .get(&selector)
            .into_iter()
            .flatten()
        {
            let entry = &self.snapshot.selectors[*index];
            evidence.push(selector_evidence(entry, RegistryConfidence::Low, at_block));

            if entry.valid_target_roles.is_empty() {
                continue;
            }

            let Some(target) = frame.to else {
                continue;
            };
            let target_matches = self
                .resolve_contract(chain_id, target, at_block)
                .iter()
                .filter_map(|contract_evidence| self.contract_role_for_evidence(contract_evidence))
                .any(|role| entry.valid_target_roles.contains(&role));

            if target_matches {
                evidence.push(selector_evidence(
                    entry,
                    RegistryConfidence::Medium,
                    at_block,
                ));
            }
        }
        evidence.sort();
        evidence.dedup();
        evidence
    }

    fn resolve_asset(
        &self,
        chain_id: u64,
        asset_id: AssetId,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        let key = asset_key(chain_id, asset_id);
        self.asset_relations_by_asset
            .get(&(chain_id, key))
            .into_iter()
            .flat_map(|indices| indices.iter())
            .filter_map(|index| {
                let entry = &self.snapshot.asset_relations[*index];
                is_valid_at(entry.valid_from_block, entry.valid_to_block, at_block).then(|| {
                    RegistryEvidenceRef {
                        entry: entry.id,
                        matched_on: RegistryMatchKind::AssetRelation,
                        source: entry.source.clone(),
                        confidence: entry.confidence.clone(),
                        valid_at: at_block,
                    }
                })
            })
            .collect()
    }

    fn resolve_factory_child(
        &self,
        chain_id: u64,
        parent: Address,
        _child: Address,
        codehash: Option<B256>,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        let Some(index) = self.factories_by_address.get(&(chain_id, parent)) else {
            return Vec::new();
        };
        let entry = &self.snapshot.factories[*index];
        let codehash_matches = match (entry.child_codehash, codehash) {
            (Some(expected), Some(actual)) => expected == actual,
            (Some(_), None) => false,
            (None, _) => true,
        };
        if !codehash_matches {
            return Vec::new();
        }
        let confidence = if entry.child_codehash.is_some() && codehash.is_some() {
            RegistryConfidence::High
        } else {
            RegistryConfidence::Medium
        };
        vec![RegistryEvidenceRef {
            entry: entry.id,
            matched_on: RegistryMatchKind::FactoryDerived { factory: entry.id },
            source: entry.source.clone(),
            confidence,
            valid_at: at_block,
        }]
    }

    fn resolve_pool_composition_event(
        &self,
        chain_id: u64,
        log: &AttributedLog,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        let Some(topic0) = log.topics.first().copied() else {
            return Vec::new();
        };
        self.factories_by_pool_created_topic
            .get(&(chain_id, topic0))
            .into_iter()
            .flat_map(|indices| indices.iter())
            .filter_map(|index| {
                let entry = &self.snapshot.factories[*index];
                (entry.factory == log.address).then(|| RegistryEvidenceRef {
                    entry: entry.id,
                    matched_on: RegistryMatchKind::PoolComposition,
                    source: entry.source.clone(),
                    confidence: entry.confidence.clone(),
                    valid_at: at_block,
                })
            })
            .collect()
    }

    fn event_semantic(&self, evidence: &RegistryEvidenceRef) -> Option<EventSemantic> {
        event_entry_by_id(&self.snapshot, evidence.entry).map(|entry| entry.semantic)
    }

    fn event_field_schema(&self, evidence: &RegistryEvidenceRef) -> Option<&EventFieldSchema> {
        event_entry_by_id(&self.snapshot, evidence.entry).and_then(|entry| entry.schema.as_ref())
    }

    fn selector_semantic(&self, evidence: &RegistryEvidenceRef) -> Option<SelectorSemantic> {
        selector_entry_by_id(&self.snapshot, evidence.entry).map(|entry| entry.semantic)
    }

    fn contract_role(&self, evidence: &RegistryEvidenceRef) -> Option<ContractRole> {
        role_for_evidence(&self.snapshot, evidence)
    }

    fn asset_relation_kind(&self, evidence: &RegistryEvidenceRef) -> Option<AssetRelationKind> {
        asset_relation_by_id(&self.snapshot, evidence.entry).map(|entry| entry.relation.clone())
    }

    fn asset_relation_controller(&self, evidence: &RegistryEvidenceRef) -> Option<Address> {
        asset_relation_by_id(&self.snapshot, evidence.entry).and_then(|entry| entry.controller)
    }

    fn asset_relation_underlying(&self, evidence: &RegistryEvidenceRef) -> Vec<String> {
        asset_relation_by_id(&self.snapshot, evidence.entry)
            .map(|entry| entry.underlying.clone())
            .unwrap_or_default()
    }

    fn protocol(&self, evidence: &RegistryEvidenceRef) -> Option<String> {
        protocol_for_evidence(&self.snapshot, evidence).map(str::to_string)
    }

    fn protocol_capabilities(&self, protocol: &str) -> Vec<ProtocolCapability> {
        self.snapshot
            .capabilities
            .iter()
            .filter(|capability| capability.protocol == protocol)
            .cloned()
            .collect()
    }
}

#[must_use]
pub fn asset_key(chain_id: u64, asset_id: AssetId) -> String {
    match asset_id {
        AssetId::NativeEth => format!("native:{chain_id}"),
        AssetId::Erc20(address) => address.to_string(),
        AssetId::Nft(collection, token_id) => format!("{collection}:erc721:{token_id}"),
        AssetId::Erc1155(collection, token_id) => format!("{collection}:erc1155:{token_id}"),
    }
}

#[must_use]
pub fn is_valid_at(valid_from_block: u64, valid_to_block: Option<u64>, at_block: u64) -> bool {
    valid_from_block <= at_block && at_block <= valid_to_block.unwrap_or(u64::MAX)
}

#[must_use]
pub fn event_entry_by_id(snapshot: &RegistrySnapshot, id: RegistryEntryId) -> Option<&EventEntry> {
    snapshot.events.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn selector_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&SelectorEntry> {
    snapshot.selectors.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn asset_relation_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&AssetRelation> {
    snapshot.asset_relations.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn factory_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&FactoryEntry> {
    snapshot.factories.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn bridge_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&BridgeEntry> {
    snapshot.bridges.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn entrypoint_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&EntryPointEntry> {
    snapshot.aa_entrypoints.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn fingerprint_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&CodeHashFingerprint> {
    snapshot.fingerprints.iter().find(|entry| entry.id == id)
}

fn event_evidence(
    entry: &EventEntry,
    matched_on: RegistryMatchKind,
    confidence: RegistryConfidence,
    valid_at: u64,
) -> RegistryEvidenceRef {
    RegistryEvidenceRef {
        entry: entry.id,
        matched_on,
        source: entry.source.clone(),
        confidence,
        valid_at,
    }
}

fn selector_evidence(
    entry: &SelectorEntry,
    confidence: RegistryConfidence,
    valid_at: u64,
) -> RegistryEvidenceRef {
    RegistryEvidenceRef {
        entry: entry.id,
        matched_on: RegistryMatchKind::FunctionSelector,
        source: entry.source.clone(),
        confidence,
        valid_at,
    }
}

#[must_use]
pub fn contract_entry_by_id(
    snapshot: &RegistrySnapshot,
    id: RegistryEntryId,
) -> Option<&ContractEntry> {
    snapshot.contracts.iter().find(|entry| entry.id == id)
}

#[must_use]
pub fn protocol_for_evidence<'a>(
    snapshot: &'a RegistrySnapshot,
    evidence: &RegistryEvidenceRef,
) -> Option<&'a str> {
    contract_entry_by_id(snapshot, evidence.entry)
        .map(|entry| entry.protocol.as_str())
        .or_else(|| {
            event_entry_by_id(snapshot, evidence.entry).map(|entry| entry.protocol.as_str())
        })
        .or_else(|| {
            selector_entry_by_id(snapshot, evidence.entry).map(|entry| entry.protocol.as_str())
        })
        .or_else(|| {
            asset_relation_by_id(snapshot, evidence.entry)
                .and_then(|entry| entry.protocol.as_deref())
        })
        .or_else(|| {
            factory_entry_by_id(snapshot, evidence.entry).map(|entry| entry.protocol.as_str())
        })
        .or_else(|| {
            bridge_entry_by_id(snapshot, evidence.entry).map(|entry| entry.protocol.as_str())
        })
        .or_else(|| {
            fingerprint_entry_by_id(snapshot, evidence.entry)
                .and_then(|entry| entry.protocol.as_deref())
        })
}

#[must_use]
pub fn role_for_evidence(
    snapshot: &RegistrySnapshot,
    evidence: &RegistryEvidenceRef,
) -> Option<ContractRole> {
    contract_entry_by_id(snapshot, evidence.entry)
        .map(|entry| entry.role.clone())
        .or_else(|| {
            factory_entry_by_id(snapshot, evidence.entry).map(|entry| entry.child_role.clone())
        })
        .or_else(|| {
            fingerprint_entry_by_id(snapshot, evidence.entry).map(|entry| entry.role.clone())
        })
        .or_else(|| match &evidence.matched_on {
            RegistryMatchKind::EventTopicAndEmitterRole { role } => Some(role.clone()),
            _ => None,
        })
}

#[must_use]
pub fn version_for_evidence<'a>(
    snapshot: &'a RegistrySnapshot,
    evidence: &RegistryEvidenceRef,
) -> Option<&'a str> {
    contract_entry_by_id(snapshot, evidence.entry)
        .and_then(|entry| entry.version.as_deref())
        .or_else(|| {
            factory_entry_by_id(snapshot, evidence.entry).and_then(|entry| entry.version.as_deref())
        })
        .or_else(|| {
            entrypoint_entry_by_id(snapshot, evidence.entry).map(|entry| entry.version.as_str())
        })
}
