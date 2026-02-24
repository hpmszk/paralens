//! Benchmark regression tests: run semantic engine on benchmark CSVs (replay fixture only).
//! Load CSV from tests/fixtures/semantic_benchmarks/*.csv and replay from tests/fixtures/replay/txs.json.
//! Assert inferred strategy matches expected for the category. No network required.

mod helpers;
mod flashloan_benchmarks;
mod arbitrage_benchmarks;
mod simple_swap_benchmarks;
mod multihop_swap_benchmarks;
mod lp_add_remove_benchmarks;
mod liquidation_benchmarks;
