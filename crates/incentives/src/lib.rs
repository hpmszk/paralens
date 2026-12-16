//! ParaLens incentive-program derivation.
//!
//! Given a Merkl campaign, this crate reconstructs what the campaign's spend
//! actually bought: time-weighted gross position per recipient, the leverage
//! behind it, and the resulting cost per dollar of independent capital.
//!
//! Merkl answers *who was rewarded, and for how much contribution*. It does not
//! answer anything about the capital standing behind that contribution — that is
//! this crate's job. The boundary between the two is enforced by [`trust`]:
//! a Merkl assertion is a [`trust::Claimed`] value and can only become an input
//! to derivation in a mode that explicitly trusts it.
//!
//! The machinery behind that boundary — content ids, claimed/derived values,
//! bounds, lineage, refusals and sealing — is the verification kernel,
//! `paralens-verify`. It is re-exported here as [`determinism`] and [`seal`] so
//! existing paths keep working; [`trust`] and [`refusal`] add this crate's
//! claimant (Merkl) and its refusal vocabulary on top.
pub mod adapters;
pub mod campaign;
pub mod cohort;
pub mod economics;
pub mod fixture;
pub mod merkl;
pub mod positions;
pub mod program;
pub mod refusal;
pub mod report;
pub mod run;
pub mod store;
pub mod trust;
pub mod verify;

pub use paralens_verify::{determinism, seal};
