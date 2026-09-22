//! Derive-mode economics.
//!
//! The chain of reasoning, and where each step's uncertainty enters:
//!
//! ```text
//!   reward_share x TWA_TVL          -> campaign gross   (Lower when eligibility-gated)
//!   account_gross - account_debt    -> account equity   (account-wide, not campaign-scoped)
//!   gross x (equity / account_gross)-> independent capital (Upper, structurally)
//!   annualized_spend / IC           -> effective cost of capital
//! ```
//!
//! Accumulation is exact decimal arithmetic throughout; there is no `f64` on any
//! path that feeds a reported number.

pub mod efficiency;
pub mod equity;
pub mod twa;
