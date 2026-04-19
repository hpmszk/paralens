//! Transaction classification root and pre-classification filter.
//!
//! Separates economic transactions (→ Layer 5 Strategy) from system transactions (→ SystemOperation).
//! Layer 5 sees only transactions that have transfers or primitives; pure system txs never get a
//! strategy label (no fake "Complex" for empty/contract-creation-only txs).

use crate::engine::{FlowState, Primitive, Transfer};

use super::classification::{StrategyClassification, StrategyContext};
use super::detector::classify as classify_strategy_inner;

/// Metadata computed from L2 transfers, L4 primitives, and EVM flags.
/// Used by the pre-classification filter to decide SystemOperation vs EconomicStrategy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransactionMetadata {
    pub has_transfer: bool,
    pub has_primitive: bool,
    pub is_contract_creation: bool,
}

/// Root classification: either an economic strategy (L5) or a system operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransactionClass {
    EconomicStrategy(StrategyClassification),
    SystemOperation(SystemOperationKind),
}

/// System operations: no economic primitives, no transfers (or creation-only).
/// Layer 5 is never invoked for these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemOperationKind {
    ContractCreation,
    EmptyCall,
    /// All other system-only distinctions (legacy contract/governance/metadata/code/unknown).
    Other,
}

/// Full context for transaction classification: L2/L3/L4 outputs + EVM flag.
/// Used to compute metadata and, when economic, to run strategy classification.
#[derive(Clone, Debug)]
pub struct TxContext<'a> {
    pub transfers: &'a [Transfer],
    pub primitives: &'a [Primitive],
    pub deltas: &'a FlowState,
    pub is_contract_creation: bool,
}

/// Compute metadata from transfer list, primitive list, and contract-creation flag.
pub fn compute_metadata(ctx: &TxContext<'_>) -> TransactionMetadata {
    TransactionMetadata {
        has_transfer: !ctx.transfers.is_empty(),
        has_primitive: !ctx.primitives.is_empty(),
        is_contract_creation: ctx.is_contract_creation,
    }
}

/// True when the transaction has no economic behavior → route to SystemOperation.
/// Layer 5 must NOT see these.
pub fn is_system_operation(metadata: &TransactionMetadata) -> bool {
    !metadata.has_primitive && !metadata.has_transfer
}

/// Classify a system-only transaction into a system operation kind.
pub fn classify_system(metadata: &TransactionMetadata) -> SystemOperationKind {
    if metadata.is_contract_creation {
        return SystemOperationKind::ContractCreation;
    }
    // No transfer, no primitive, not creation → empty/code-only call
    SystemOperationKind::EmptyCall
}

/// Top-level classification: pre-filter, then either SystemOperation or EconomicStrategy.
///
/// 1. Compute metadata from TxContext.
/// 2. If has_primitive == false AND has_transfer == false → SystemOperation(classify_system(metadata)).
/// 3. Else → EconomicStrategy(Layer 5 classify).
pub fn classify_transaction(ctx: TxContext<'_>) -> TransactionClass {
    let metadata = compute_metadata(&ctx);
    if is_system_operation(&metadata) {
        return TransactionClass::SystemOperation(classify_system(&metadata));
    }
    let strategy = classify_strategy_inner(&StrategyContext {
        primitives: ctx.primitives.to_vec(),
        deltas: ctx.deltas.clone(),
    });
    TransactionClass::EconomicStrategy(strategy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AssetId, FlowEntry, FlowState, MovementSource, PrimitiveKind, Transfer};
    use crate::stratergy_topology::TopologyKind;
    use alloy_primitives::{Address, I256, U256};
    use ahash::AHashMap;

    fn empty_flow() -> FlowState {
        FlowState {
            per_address_asset: AHashMap::new(),
            flow_hash: [0u8; 32],
            conservation_warnings: Vec::new(),
        }
    }

    fn flow_from_nets(nets: &[(Address, AssetId, I256)]) -> FlowState {
        let per_address_asset: AHashMap<_, _> = nets
            .iter()
            .map(|&(addr, asset, net)| {
                (
                    (addr, asset),
                    FlowEntry {
                        gross_in: U256::ZERO,
                        gross_out: U256::ZERO,
                        net,
                    },
                )
            })
            .collect();
        FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: Vec::new(),
        }
    }

    #[test]
    fn metadata_empty_tx_no_creation() {
        let flow = empty_flow();
        let ctx = TxContext {
            transfers: &[],
            primitives: &[],
            deltas: &flow,
            is_contract_creation: false,
        };
        let m = compute_metadata(&ctx);
        assert!(!m.has_transfer);
        assert!(!m.has_primitive);
        assert!(!m.is_contract_creation);
        assert!(is_system_operation(&m));
        assert_eq!(classify_system(&m), SystemOperationKind::EmptyCall);
    }

    #[test]
    fn metadata_empty_tx_contract_creation() {
        let flow = empty_flow();
        let ctx = TxContext {
            transfers: &[],
            primitives: &[],
            deltas: &flow,
            is_contract_creation: true,
        };
        let m = compute_metadata(&ctx);
        assert!(is_system_operation(&m));
        assert_eq!(classify_system(&m), SystemOperationKind::ContractCreation);
    }

    #[test]
    fn classify_transaction_system_operation_creation() {
        let flow = empty_flow();
        let ctx = TxContext {
            transfers: &[],
            primitives: &[],
            deltas: &flow,
            is_contract_creation: true,
        };
        let class = classify_transaction(ctx);
        assert!(matches!(
            class,
            TransactionClass::SystemOperation(SystemOperationKind::ContractCreation)
        ));
    }

    #[test]
    fn classify_transaction_system_operation_empty_call() {
        let flow = empty_flow();
        let ctx = TxContext {
            transfers: &[],
            primitives: &[],
            deltas: &flow,
            is_contract_creation: false,
        };
        let class = classify_transaction(ctx);
        assert!(matches!(
            class,
            TransactionClass::SystemOperation(SystemOperationKind::EmptyCall)
        ));
    }

    #[test]
    fn classify_transaction_economic_strategy_when_has_transfer() {
        let a = Address::ZERO;
        let b = Address::from([1u8; 20]);
        let flow = flow_from_nets(&[
            (
                a,
                AssetId::NativeEth,
                (-I256::from_raw(U256::from(100u128))),
            ),
            (b, AssetId::NativeEth, I256::from_raw(U256::from(100u128))),
        ]);
        let p = crate::engine::Primitive::new(
            PrimitiveKind::SingleAssetOutflow,
            vec![a],
            vec![AssetId::NativeEth],
            vec![],
        );
        let t = Transfer {
            transfer_id: 0,
            from: a,
            to: b,
            asset: AssetId::NativeEth,
            amount: U256::from(100u128),
            execution_index: 0,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        };
        let transfers = [t];
        let primitives = [p];
        let ctx = TxContext {
            transfers: &transfers,
            primitives: &primitives,
            deltas: &flow,
            is_contract_creation: false,
        };
        let class = classify_transaction(ctx);
        match &class {
            TransactionClass::EconomicStrategy(s) => {
                assert_eq!(s.topology, TopologyKind::PureTransfer);
            }
            TransactionClass::SystemOperation(_) => panic!("expected EconomicStrategy"),
        }
    }
}
