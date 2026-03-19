//! Production-grade product API for transaction intelligence.
//!
//! Tiered, compact, enum-locked response shape derived from internal engine output.
//! See `build_product_response` and the validation layer.

mod contract;
mod renderer;
mod validation;

pub use contract::*;
pub use renderer::build_product_response;
pub use validation::{validate_product_response, ValidationError};
