//! Contract classification jobs.
//!
//! - [`rules`] (`classify.rules`): exact structural rules over runtime
//!   bytecode. Observed findings only; abstains on everything else.
//! - [`behaviour`] (`classify.behaviour`): an inferred `drainer` signal from
//!   on-chain behaviour. Its confidence is fixed and documented as
//!   uncalibrated until the evaluation set holds enough drainer labels.
//!
//! Abstaining is deliberate: the evaluation gate rewards precision first, and
//! a model-based classifier only replaces a rule once it beats it on the
//! labelled set.

pub mod behaviour;
pub mod rules;
