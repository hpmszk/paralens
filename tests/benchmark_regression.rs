//! Benchmark regression test crate: runs semantic engine on benchmark CSVs using replay fixture.
//! No network required. Populate tests/fixtures/semantic_benchmarks/*.csv and
//! tests/fixtures/replay/txs.json to run assertions.

mod benchmarks;
mod replay_fixture;
