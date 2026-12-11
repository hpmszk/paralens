//! ParaLens verification kernel.
//!
//! A ParaLens number is only worth selling if a third party can reproduce it,
//! knows which way it may be wrong, can see what it was computed from, and is
//! told plainly when there was no sound basis for it. This crate is the set of
//! types that make those four properties structural rather than conventional:
//!
//! * [`determinism`] — canonical JSON and blake3 content ids, so identical
//!   inputs always produce identical identities.
//! * [`trust`] — [`Claimed`] versus [`Derived`]: what someone *asserts* versus
//!   what was *re-derived*, with [`Bound`] and [`Lineage`] attached to every
//!   derived value.
//! * [`refusal`] — a withheld number with a typed reason, kept in place of the
//!   value rather than dropped.
//! * [`seal`] — the [`Sealed`] contract: a hash view, a recorded output hash,
//!   and verification that the two still agree.
//! * [`finality`] — whether a measurement may still move.
//! * [`chain`] — chain identity (invariant I10): a declared chain is checked
//!   against the chain an endpoint reports.
//!
//! The kernel is product-agnostic. A product names its own claim sources (for
//! the incentives crate, Merkl) and decides what may unlock trusting them; the
//! kernel guarantees that nothing else can.

pub mod chain;
pub mod determinism;
pub mod finality;
pub mod refusal;
pub mod seal;
pub mod trust;

pub use determinism::{content_id, CanonicalError, ContentId};
pub use finality::Finality;
pub use refusal::Refusal;
pub use seal::Sealed;
pub use trust::{Bound, Claimant, Claimed, Derived, Lineage, Source};
