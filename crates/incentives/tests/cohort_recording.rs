//! A recorded cohort run replays to the same sealed artifact.
//!
//! `RecordingAccess` is how a live run becomes a fixture. If replay could
//! differ from the recorded run, a fixture minted from production would pin a
//! number the live run never produced — so the round trip is asserted on the
//! output hash, for both measurement methods.

use std::path::{Path, PathBuf};

use paralens_incentives::fixture::{FixtureChainAccess, FixtureMerklClient, RecordingAccess};
use paralens_incentives::run::cohort::{execute, CohortOptions, CohortReport};
use paralens_incentives::run::verify::ReconstructionAccess;
use paralens_incentives::seal::Sealed;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/campaigns")
        .join(name)
}

fn campaign_id(dir: &Path) -> String {
    let merkl: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("merkl.json")).expect("merkl"))
            .expect("json");
    merkl["campaign"]["campaignId"]
        .as_str()
        .expect("id")
        .to_string()
}

async fn run(dir: &Path, chain: &dyn ReconstructionAccess) -> CohortReport {
    execute(
        &FixtureMerklClient::new(dir),
        chain,
        &CohortOptions::new(campaign_id(dir)),
    )
    .await
    .expect("cohort run")
}

async fn round_trip(name: &str) {
    let source = fixture(name);
    let original = FixtureChainAccess::load(&source)
        .expect("load")
        .expect("state");

    let recorder = RecordingAccess::new(&original);
    let recorded = run(&source, &recorder).await;

    let replay_dir = std::env::temp_dir().join(format!(
        "paralens-replay-{}-{}",
        name.replace('/', "-"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&replay_dir);
    std::fs::create_dir_all(&replay_dir).expect("temp dir");
    std::fs::copy(source.join("merkl.json"), replay_dir.join("merkl.json")).expect("copy merkl");
    std::fs::write(
        replay_dir.join("state.json"),
        serde_json::to_vec_pretty(&recorder.state_json()).expect("state"),
    )
    .expect("write state");

    let replayed_access = FixtureChainAccess::load(&replay_dir)
        .expect("load")
        .expect("state");
    let replayed = run(&replay_dir, &replayed_access).await;
    let _ = std::fs::remove_dir_all(&replay_dir);

    assert!(
        recorded.established_anything(),
        "{name}: the recorded run measured nothing"
    );
    assert_eq!(
        recorded.output_hash, replayed.output_hash,
        "{name}: replay of a recorded run must seal identically"
    );
    assert!(replayed.verify_hash().expect("verify"), "{name}");
}

#[tokio::test]
async fn a_recorded_sampled_run_replays_identically() {
    round_trip("ethereum/cohort_lending_sampled").await;
}

#[tokio::test]
async fn a_recorded_open_horizon_run_with_a_refused_recipient_replays_identically() {
    round_trip("ethereum/cohort_morpho_collateral_open").await;
}

#[tokio::test]
async fn a_recorded_transfer_run_replays_identically() {
    round_trip("ethereum/cohort_enter_and_exit").await;
}
