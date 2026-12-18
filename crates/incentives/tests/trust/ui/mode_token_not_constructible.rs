// The derive-mode capability is crate-private: only `run::derive` decides that
// a run trusts Merkl, so no test or downstream binary may mint one.
use paralens_incentives::trust::{Derive, ModeToken};

fn main() {
    let _forged = ModeToken::<Derive>::mint();
}
