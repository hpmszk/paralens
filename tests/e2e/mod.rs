//! E2E testing framework: curated addresses, fixture management, assertion helpers.
//!
//! Covers all 14 SCORE v2 strategies across 10 mainnet addresses.
//! Tests run offline from fixtures (no network required at test time).

#![allow(dead_code)]

pub mod addresses;
pub mod assertions;
pub mod fixture;
