//! Regression: lp_add_remove_sample.csv — expect LiquidityProvision or LiquidityRemoval.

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
fn lp_add_remove_benchmark_regression() {
    let path = benchmark_dir().join("lp_add_remove_sample.csv");
    let hashes = load_benchmark_csv(&path);
    if hashes.is_empty() {
        return;
    }
    let replay = replay_path();
    let map = replay_map(Some(&replay));
    let expected = ExpectedSemantics::lp_add_remove();
    for hash in hashes {
        let raw = match map.get(&hash) {
            Some(r) => r,
            None => continue,
        };
        let (semantic, shape, funding) = run_engine(raw);
        assert!(
            expected.matches(semantic, &shape, &funding),
            "tx {}: semantic={:?} narrative_shape={} funding={}; expected lp_add_remove",
            hash,
            semantic,
            shape,
            funding
        );
    }
}
