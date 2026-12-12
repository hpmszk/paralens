//! Contract classification jobs.
//!
//! [`rules`] is version 0: exact structural rules over runtime bytecode, no
//! model and no confidence scores. It names only families a reader can confirm
//! from the cited bytes, and abstains on everything else. Abstaining is
//! deliberate: the evaluation gate rewards precision first, and a model-based
//! classifier only replaces a rule once it beats it on the labelled set.

pub mod rules;
