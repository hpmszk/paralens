//! The evaluation gate.
//!
//! The labelled set is the first piece of infrastructure, ahead of the archive:
//! a classifier's findings are only worth selling with a measured precision.
//!
//! * [`labels`] — the hand-labelled set: one JSON object per line, every label
//!   with a note saying how the labeller knows.
//! * [`score`] — precision, coverage and every miss for one set of predictions.
//! * [`gate`] — current predictions against the last approved baseline, scored
//!   on the *same* labels: a version ships only if it loses nothing the
//!   baseline got right and its precision does not drop.

pub mod gate;
pub mod labels;
pub mod score;

pub use gate::{Baseline, GateReport};
pub use labels::Label;
pub use score::Scorecard;
