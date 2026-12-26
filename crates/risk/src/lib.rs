//! Risk intelligence: how close a leveraged account is to liquidation, worked
//! out from its positions and the venue's published margin rules.
//!
//! The question this crate answers is whether that number can be produced
//! **independently**. The venue's own liquidation price is therefore never an
//! input. It is held as a [`paralens_verify::Claimed`] value, which can be
//! compared with a derived price and cannot be read into one: its claimant's
//! authority type has no values, so trusting it does not compile.
//!
//! What *is* taken on trust from the venue is account state: position sizes,
//! balances and mark prices. Every derived value records that in its lineage.
//!
//! * [`margin`]: tiered maintenance margin.
//! * [`pool`]: a pool of collateral backing positions, and the price at which
//!   one of them makes the pool liquidatable.
//! * [`hyperliquid`]: the adapter for one venue: reading a snapshot of an
//!   account, checking it against the venue's figures, and replaying an
//!   account's public history up to a liquidation that happened.
//!
//! Everything here is pure and offline. Fetching is the CLI's job
//! (`paralens risk`).

pub mod hyperliquid;
pub mod margin;
pub mod pool;

pub use margin::{MarginTable, MarginTableError, Tier};
pub use pool::{liquidation_price, Position};
