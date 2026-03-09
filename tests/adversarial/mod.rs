//! Adversarial test modules: self-transfer, circular, fake exchange, zero-value, gas-only, reverted.

pub(crate) mod helpers;

pub mod circular;
pub mod fake_exchange;
pub mod gas_only;
pub mod reverted;
pub mod self_transfer;
pub mod zero_value;
