//! Regression: liquidation_sample.csv — expect Liquidation or FlashLoanLiquidation.

use std::path::PathBuf;

use super::helpers::{load_benchmark_csv, replay_map, run_engine, ExpectedSemantics};

fn benchmark_dir() -> PathBuf {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(manifest).join("tests/fixtures/semantic_benchmarks")
}

fn replay_path() -> PathBuf {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(manifest).join("tests/fixtures/replay/txs.json")
}

#[test]
fn liquidation_benchmark_regression() {
    let path = benchmark_dir().join("liquidation_sample.csv");
    let hashes = load_benchmark_csv(&path);
    if hashes.is_empty() {
        return;
    }
    let replay = replay_path();
    let map = replay_map(Some(&replay));
    let expected = ExpectedSemantics::liquidation();
    for hash in hashes {
        let raw = match map.get(&hash) {
            Some(r) => r,
            None => continue,
        };
        let (semantic, shape, funding) = run_engine(raw);
        assert!(
            expected.matches(semantic, &shape, &funding),
            "tx {}: semantic={:?} narrative_shape={} funding={}; expected liquidation",
            hash,
            semantic,
            shape,
            funding
        );
    }
}
