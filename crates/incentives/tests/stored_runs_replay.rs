//! Every sealed artifact in a real store must still hash to its recorded
//! `output_hash`.
//!
//! This is the check that guards refactors of the hashing path itself: a change
//! to how lineage, bounds or refusals serialize would leave every hermetic
//! fixture green (they re-seal from scratch) while silently orphaning every run
//! already handed to a sponsor. Only artifacts sealed by an *earlier* build can
//! catch that, so this test reads a store rather than fixtures.
//!
//! It runs only when pointed at one, and is a no-op in CI. The path must be
//! absolute: cargo runs tests from the crate directory.
//!
//! ```bash
//! PARALENS_STORED_RUNS_DIR="$PWD/.paralens_data" \
//!   cargo test -p paralens-incentives --test stored_runs_replay -- --nocapture
//! ```

use paralens_incentives::seal::Sealed;
use paralens_incentives::store::{file::FileRunStore, CohortStore, RunStore, VerifyStore};

#[tokio::test]
async fn every_stored_artifact_still_verifies() {
    let Ok(root) = std::env::var("PARALENS_STORED_RUNS_DIR") else {
        eprintln!("[stored_runs_replay] PARALENS_STORED_RUNS_DIR unset; skipping");
        return;
    };
    let store = FileRunStore::open(&root).expect("open store");
    let mut broken = Vec::new();

    let summaries = store.list_runs().await.expect("list runs");
    for summary in &summaries {
        let report = store
            .load_run(&summary.run_id)
            .await
            .expect("load run")
            .expect("listed run is loadable");
        if !report.verify_hash().expect("canonicalize run") {
            broken.push(format!("run {}", summary.run_id));
        }
    }

    let cohorts = store.list_cohorts().await.expect("list cohorts");
    for entry in &cohorts {
        if !entry.report.verify_hash().expect("canonicalize cohort") {
            broken.push(format!("cohort {}", entry.report.run_id));
        }
    }

    let verifies = store.list_verifies().await.expect("list verify runs");
    for entry in &verifies {
        if !entry.report.verify_hash().expect("canonicalize verify run") {
            broken.push(format!("verify {}", entry.report.run_id));
        }
    }

    eprintln!(
        "[stored_runs_replay] {} runs, {} cohorts, {} verify runs checked; {} broken",
        summaries.len(),
        cohorts.len(),
        verifies.len(),
        broken.len()
    );
    assert!(broken.is_empty(), "artifacts no longer verify: {broken:#?}");
}
