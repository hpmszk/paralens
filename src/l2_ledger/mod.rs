#![forbid(unsafe_code)]

mod builder;
pub mod tvfg;

pub use builder::{
    build_tvfg, LedgerBuildError, BURN_SINK_ADDRESS, MINT_SOURCE_ADDRESS,
};
