//! Cheap routing classifier for truth-path trace requirements.

pub mod complexity;
pub mod l1_reconstruction;

pub use complexity::{classify_truth_requirement, TruthRequirement};
pub use l1_reconstruction::L1ReconstructionProvenance;
