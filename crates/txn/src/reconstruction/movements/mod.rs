//! Execution movement extraction.

pub mod canonicalize;
pub mod hash;
pub(crate) mod log_host;
pub(crate) mod timeline;
mod types;
pub mod v4;

pub use canonicalize::canonicalize_movements;
pub use hash::{keccak256, movement_id, movement_id_synthetic, MOVEMENT_ID_ABSENT};
pub(crate) use types::{
    encode_asset_wire, ERC1155_TRANSFER_SINGLE_TOPIC0, ERC20_TOPIC0, TX_STATUS_SUCCESS,
    WETH_DEPOSIT_TOPIC0, WETH_WITHDRAWAL_TOPIC0,
};
pub use types::{
    reconstruct_movements, AssetId, Movement, MovementOrigin, MovementSource, Movements,
    NonEconomicMovement, NonEconomicReason,
};

#[must_use]
pub fn split_economic_movements(movements: Vec<Movement>) -> Movements {
    let mut economic = Vec::with_capacity(movements.len());
    let mut non_economic = Vec::new();
    for movement in movements {
        if movement.from == movement.to {
            non_economic.push(NonEconomicMovement {
                movement,
                reason: NonEconomicReason::SelfTransfer,
            });
            continue;
        }
        if movement.amount.is_zero() {
            non_economic.push(NonEconomicMovement {
                movement,
                reason: NonEconomicReason::ZeroAmount,
            });
            continue;
        }
        economic.push(movement);
    }
    Movements {
        economic,
        non_economic,
    }
}
