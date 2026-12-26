//! Hyperliquid: the first venue.
//!
//! * [`wire`]: the parts of the public `info` API this crate reads.
//! * [`rules`]: which margin table and which collateral apply to a position.
//! * [`snapshot`]: derive every margin figure for an account and compare it
//!   with the one Hyperliquid reports.
//! * [`history`]: rebuild an account's balance from its public history, and ask
//!   whether past liquidations happened where the rules say they should.
//! * [`watch`]: follow live accounts, call liquidations before they happen, and
//!   score the calls.

pub mod history;
pub mod rules;
pub mod snapshot;
pub mod watch;
pub mod wire;

use paralens_verify::{Claimant, ContentId, Lineage};

/// The one public endpoint. It serves mainnet only and reports no chain id, so
/// invariant I10 is met by never accepting another host.
pub const INFO_URL: &str = "https://api.hyperliquid.xyz/info";

/// Hyperliquid's own risk figures: the claims under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HyperliquidRisk;

/// Has no values, so a [`paralens_verify::Claimed`] risk figure can be compared
/// and never trusted.
#[derive(Debug)]
pub enum Never {}

impl Claimant for HyperliquidRisk {
    const NAME: &'static str = "hyperliquid_risk";
    type Authority = Never;
}

/// Lineage of everything derived from a snapshot: position sizes, balances and
/// marks are Hyperliquid's word. The name differs from
/// [`HyperliquidRisk::NAME`] because these are the inputs, not the figures
/// being checked.
#[must_use]
pub fn state_lineage(snapshot: ContentId) -> Lineage {
    Lineage::trusted("hyperliquid_state", snapshot)
}
