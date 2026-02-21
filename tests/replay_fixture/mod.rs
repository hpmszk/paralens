//! Replay fixture format and loader for Level 4 mainnet replay testing.
//!
//! Fixture file: `tests/fixtures/replay/txs.json` (or path from env `REPLAY_FIXTURE_PATH`).
//! Each entry is a serialized RawTransaction (hex for hashes/addresses/amounts).
//! Populate via: `cargo run --bin fetch_replay_txs -- <count>` (requires HyperSync).

mod schema;
mod loader;

pub use loader::load_replay_txs;
