//! Derive-mode economics.
//!
//! The chain of reasoning, and where each step's uncertainty enters:
//!
//! ```text
//!   reward_share x TWA_TVL          -> campaign gross   (Lower when eligibility-gated)
//!   account_gross - account_debt    -> account equity   (account-wide, not campaign-scoped)
//!   gross x (equity / account_gross)-> independent capital (Upper, structurally)
//!   annualized_spend / IC           -> effective cost of capital
//!   gross - IC                      -> borrowed portion  (Lower, since IC is Upper)
//!   gross / IC                      -> balance-sheet expansion multiple
//! ```
//!
//! Program-level sums and the cross-program field are likewise projections
//! over stored summaries (see [`rollup`]).
//!
//! The last two are a *projection* of a sealed run rather than a measurement
//! (see [`composition`]): they consume no input the run did not already pin.
//!
//! Accumulation is exact decimal arithmetic throughout; there is no `f64` on any
//! path that feeds a reported number.

pub mod composition;
pub mod efficiency;
pub mod equity;
pub mod platform;
pub mod rollup;
pub mod twa;
