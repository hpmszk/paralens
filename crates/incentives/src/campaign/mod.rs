//! The campaign as a typed, validated object.
//!
//! Merkl's `params` is a typed struct already, so there is no prose to compile.
//! What there *is* to do is decide whether a campaign's scoring is one this
//! crate may model at all — and that decision is **default-deny**. The set of
//! things that break `reward share == contribution share` is open-ended, so
//! enumerating what breaks it is a losing game; [`rules`] instead accepts a
//! small allowlist and refuses everything else.

pub mod rules;
pub mod window;
