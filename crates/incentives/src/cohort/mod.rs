//! Cohort behavior: who responded to an incentive, what capital structure they
//! brought, and what changed around the campaign.
//!
//! The rest of this crate answers two questions about a campaign's *numbers* —
//! what did the spend buy (derive mode), and did the engine compute what the
//! rules say (verify mode). This module answers a third, about its
//! *participants*: a campaign with 215 recipients and 10 that matter is not a
//! campaign with 215 participants, and no figure a sponsor currently sees says
//! so.
//!
//! Three deliberate constraints run through all of it:
//!
//! 1. **Facts, not causes.** [`windows`] exists so that "changed versus
//!    baseline" is a measurement. It never becomes "caused by the incentive",
//!    and the type names are chosen so a caller cannot write that by accident.
//! 2. **Absence is not zero.** Every summary here returns `None` when nothing
//!    was measured, because a cohort nobody read is not a cohort with no
//!    concentration and no risk.
//! 3. **Provenance travels.** Concentration is computed from Merkl's published
//!    rewards, so it carries `Lineage::trusted_merkl` and invariant I8 forbids
//!    presenting it as verification of Merkl. Risk is read from chain state and
//!    carries `Lineage::chain_state`.

pub mod concentration;
pub mod risk;
pub mod windows;

pub use concentration::{concentration, Concentration};
pub use risk::{risk_concentration, RiskConcentration, RiskInput, THIN_HEALTH_FACTOR};
pub use windows::{CohortWindows, WindowComparison, RETENTION_HORIZON_SECONDS};
