//! Verify mode.
//!
//! Derive mode asks *what did the spend buy*, taking Merkl's reward shares on
//! trust. Verify mode asks a different question — *did the engine compute what
//! the rules say?* — and may take nothing on trust, because using the answer as
//! an input would assume the conclusion.
//!
//! So a recipient's share is rebuilt from the event log ([`crate::positions`]),
//! anchored against chain state, time-weighted over the campaign window, and
//! only then compared against what Merkl claimed. The comparison is the output;
//! the claim never becomes an input. [`crate::trust::Claimed`] makes that a
//! compile error rather than a convention.
//!
//! A raw difference is not yet a finding. Most divergence has a mundane
//! explanation — a rebasing asset, an eligibility hook, a forwarder — and
//! [`divergence`] exists to name those before anything is called unexplained.

pub mod divergence;
