pub mod bytecode;
pub mod enriched_transfer;
pub mod error;
pub mod event_sigs;
pub mod hints;
pub mod registry;

use std::cmp::Ordering;
use std::collections::BTreeMap;

use alloy_primitives::Address;

pub use bytecode::{BytecodeIndex, FixedBytecodeIndex};
pub use enriched_transfer::{CallType, ChainSpecTag, EnrichedTransfer, TransferRef};
pub use error::EnrichmentError;
use event_sigs::{lookup_topic0, EVENT_SIG_CONFIDENCE};
use hints::better_hint;
pub use hints::{HintSource, ProtocolHint, ProtocolHints, ProtocolKind};
use registry::{lookup_address, REGISTRY_VERSION};

use alloy_primitives::B256;

use crate::reconstruction::attribution::AttributedTransaction;
use crate::reconstruction::{AssetId, Movement};

fn token_address_for_asset(asset: &AssetId) -> Address {
    match asset {
        AssetId::NativeEth => Address::ZERO,
        AssetId::Erc20(a) => *a,
        AssetId::Nft(collection, _) => *collection,
        AssetId::Erc1155(a, _) => *a,
    }
}

fn chain_spec_tags_for_transfer(
    transfer: &Movement,
    sighash: Option<[u8; 4]>,
    event_signature: Option<B256>,
) -> Vec<ChainSpecTag> {
    let _ = transfer;
    let mut tags = Vec::new();

    use crate::reconstruction::movements::{WETH_DEPOSIT_TOPIC0, WETH_WITHDRAWAL_TOPIC0};

    if let Some(topic0) = event_signature {
        if topic0 == B256::from(WETH_DEPOSIT_TOPIC0) {
            tags.push(ChainSpecTag::WrappedNativeDeposit);
        }
        if topic0 == B256::from(WETH_WITHDRAWAL_TOPIC0) {
            tags.push(ChainSpecTag::WrappedNativeWithdraw);
        }
    }

    const WRAPPED_NATIVE_DEPOSIT_ETH: [u8; 4] = [0xd0, 0xe3, 0x0d, 0xb0];
    const WRAPPED_NATIVE_WITHDRAW_ETH: [u8; 4] = [0x2e, 0x1a, 0x7d, 0x4d];
    const ENTRY_POINT_HANDLE_OPS: [u8; 4] = [0x1f, 0xad, 0x94, 0x8c];
    const MULTICALL_AGGREGATE: [u8; 4] = [0x25, 0x2d, 0xba, 0x42];

    if let Some(sg) = sighash {
        if sg == WRAPPED_NATIVE_DEPOSIT_ETH {
            tags.push(ChainSpecTag::WrappedNativeDeposit);
        }
        if sg == WRAPPED_NATIVE_WITHDRAW_ETH {
            tags.push(ChainSpecTag::WrappedNativeWithdraw);
        }
        if sg == ENTRY_POINT_HANDLE_OPS {
            tags.push(ChainSpecTag::EntryPointHandleOps);
        }
        if sg == MULTICALL_AGGREGATE {
            tags.push(ChainSpecTag::MulticallAggregate);
        }
    }

    tags.sort();
    tags.dedup();
    tags
}

#[must_use]
pub fn enrich(
    transfers: &[Movement],
    attribution: &AttributedTransaction,
    bytecode_index: Option<&dyn BytecodeIndex>,
) -> Result<Vec<EnrichedTransfer>, EnrichmentError> {
    transfers
        .iter()
        .enumerate()
        .map(|(idx, transfer)| enrich_one(idx, transfer, attribution, bytecode_index))
        .collect()
}

fn enrich_one(
    transfer_index: usize,
    transfer: &Movement,
    attribution: &AttributedTransaction,
    bytecode_index: Option<&dyn BytecodeIndex>,
) -> Result<EnrichedTransfer, EnrichmentError> {
    let frame_index = transfer
        .frame_index
        .ok_or(EnrichmentError::MissingFrameAttribution {
            transfer_id: transfer.movement_id,
        })?;
    let frame =
        attribution
            .frames
            .get(frame_index)
            .ok_or(EnrichmentError::FrameIndexOutOfBounds {
                transfer_id: transfer.movement_id,
                frame_index,
            })?;
    let call_type = frame.call_type;
    let storage_owner = storage_owner(call_type, frame.from, frame.to);
    let event_signature = transfer.log_index.and_then(|log_index| {
        attribution
            .attributed_logs
            .iter()
            .find(|log| log.log_index == log_index)
            .and_then(|log| log.topics.first().copied())
    });
    // INVARIANT: L2 never corrects fee-on-transfer or rebasing amounts. L1's log amount is
    // already sealed truth; later economic layers may reconcile balance deltas if needed.
    let hints = generate_hints(storage_owner, event_signature, bytecode_index);

    let from = transfer.from;
    let to = transfer.to;
    let chain_spec_tags = chain_spec_tags_for_transfer(transfer, frame.sighash, event_signature);

    Ok(EnrichedTransfer {
        transfer_ref: TransferRef(transfer_index),
        movement_id: transfer.movement_id,
        frame_index,
        execution_index: transfer.execution_index,
        call_depth: transfer.call_depth,
        log_index: transfer.log_index,
        trace_raw_index: transfer.trace_raw_index,
        movement_source: transfer.movement_source,
        trace_address: transfer.origin_trace.clone(),
        origin_uncertain: transfer.origin_uncertain,
        call_type,
        caller: frame.from,
        storage_owner,
        sighash: frame.sighash,
        event_signature,
        hints,
        from,
        to,
        raw_from: from,
        raw_to: to,
        token_address: token_address_for_asset(&transfer.asset),
        movement_asset: transfer.asset,
        amount: transfer.amount,
        chain_spec_tags,
    })
}

fn storage_owner(call_type: CallType, caller: Address, callee: Option<Address>) -> Address {
    match call_type {
        CallType::DelegateCall => caller,
        CallType::Create | CallType::Create2 => callee.unwrap_or(Address::ZERO),
        CallType::Call
        | CallType::StaticCall
        | CallType::CallCode
        | CallType::SelfDestruct
        | CallType::TopLevel => callee.unwrap_or(Address::ZERO),
    }
}

fn generate_hints(
    storage_owner: Address,
    event_signature: Option<alloy_primitives::B256>,
    bytecode_index: Option<&dyn BytecodeIndex>,
) -> ProtocolHints {
    let mut hints = Vec::new();
    if let Some((kind, confidence)) = lookup_address(storage_owner) {
        hints.push(ProtocolHint {
            kind,
            confidence,
            source: HintSource::StaticRegistry {
                registry_version: REGISTRY_VERSION,
            },
        });
    }
    if let Some(index) = bytecode_index {
        for (kind, similarity_score) in index.lookup(storage_owner) {
            hints.push(ProtocolHint {
                kind,
                confidence: similarity_score as f32 / 10_000.0,
                source: HintSource::BytecodeFingerprint { similarity_score },
            });
        }
    }
    if let Some(topic0) = event_signature {
        if let Some((kind, abi_id)) = lookup_topic0(topic0) {
            hints.push(ProtocolHint {
                kind,
                confidence: EVENT_SIG_CONFIDENCE,
                source: HintSource::EventSignatureRegistry { abi_id },
            });
        }
    }
    finalize_hints(hints)
}

fn finalize_hints(hints: Vec<ProtocolHint>) -> ProtocolHints {
    let mut by_kind: BTreeMap<ProtocolKind, ProtocolHint> = BTreeMap::new();
    for mut hint in hints {
        let original = hint.confidence;
        if !hint.confidence.is_finite() {
            tracing::warn!(original, "clamping non-finite hint confidence");
            hint.confidence = 0.0;
        } else if !(0.0..=1.0).contains(&hint.confidence) {
            tracing::warn!(original, "clamping out-of-range hint confidence");
            hint.confidence = hint.confidence.clamp(0.0, 1.0);
        }

        match by_kind.get_mut(&hint.kind) {
            Some(existing) if better_hint(&hint, existing) => {
                *existing = hint;
            }
            Some(_) => {}
            None => {
                by_kind.insert(hint.kind.clone(), hint);
            }
        }
    }

    let mut sorted_hints: Vec<_> = by_kind.into_values().collect();
    sorted_hints.sort_by(|a, b| {
        a.kind
            .ordinal()
            .cmp(&b.kind.ordinal())
            .then_with(|| {
                b.confidence
                    .partial_cmp(&a.confidence)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| a.source.priority().cmp(&b.source.priority()))
    });
    ProtocolHints::new(sorted_hints)
}
