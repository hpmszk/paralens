//! Tripwire — real-time onchain loss prevention built on the ParaLens engine.
//!
//! Tripwire turns the single-transaction intelligence engine (L0–L6) into a
//! guardian: it watches the wallets/contracts an organization cares about,
//! explains every relevant transaction in plain English and dollars, and raises
//! a high-precision alert — or a pre-sign verdict — the instant money is in
//! danger.
//!
//! The engine layers stay pure and untouched; Tripwire is a thin layer on top:
//!
//! * [`risk`] — the pure, two-channel risk engine (feed always, alerts only on
//!   unambiguous danger). Shared by the reactive (Sentry) and pre-sign
//!   (Gatekeeper) paths.
//! * [`adapter`] — builds a [`risk::RiskInput`] from a live `TransactionAnalysis`
//!   for a watched address.

pub mod adapter;
pub mod report;
pub mod risk;

pub use adapter::{risk_input_from_analysis, CounterpartyOracle, NoOracle};
pub use report::{AlertReport, FeedReport, TripwireReport};
pub use risk::{
    assess, Alert, ApprovalFact, Assessment, Counterparty, FeedEntry, RiskInput, RuleId, Severity,
    Verdict, WatchConfig,
};
