//! L2 Ledger / TVFG layer tests — see `tests/docs/L3_TESTING.md` §2.
//!
//! Layout: `common` holds Evidence/TVFG builders and invariant checkers; each module maps to
//! documented `TEST-L2-*` IDs.

mod common;
mod edges;
mod lanes;
mod nodes;
mod optional_live;
