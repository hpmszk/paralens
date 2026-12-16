//! Event-sourced balance reconstruction.
//!
//! Derive mode takes Merkl's reward shares on trust and reads chain state at a
//! handful of blocks. Verify mode may do neither: to test a claim you cannot
//! use it as an input, and a point-in-time read says nothing about the time
//! integral the reward was computed from.
//!
//! So this module rebuilds a holder's balance from the event log — anchored by
//! one on-chain read at the window start, then stepped forward event by event.
//! [`anchor`] is what makes that trustworthy: the reconstruction must reproduce
//! an independent on-chain read at every sampled block, **exactly**. Merkl's own
//! engine reconciles at 1% tolerance; a reconstruction that claims to verify
//! someone else's arithmetic has no business being approximate.

//!
//! [`venue`] is the other half: lending positions that cannot be rebuilt from
//! events at all (an aToken accrues with no `Transfer`; Morpho collateral has
//! no token) and are read point by point from the protocol instead.

pub mod anchor;
pub mod erc20;
pub mod series;
pub mod venue;
