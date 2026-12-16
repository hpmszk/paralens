//! Invariant I5 — the reconstruction anchor.
//!
//! A balance rebuilt from events is only worth something if it reproduces what
//! the chain says. This compares the reconstruction against independent
//! `balanceOf` reads at sampled blocks and requires **exact** equality.
//!
//! Exact, not approximate, and deliberately so. Merkl's own engine reconciles
//! event-derived totals against on-chain values at a 1% tolerance. A system
//! whose purpose is to check someone else's arithmetic cannot claim a looser
//! standard than the arithmetic it is checking — and for a fungible balance
//! there is no source of legitimate drift to absorb. Any mismatch means a
//! missed log, a bad decode, or a gap in the range.

use alloy_primitives::U256;

use crate::positions::series::BalanceSeries;

/// An independent on-chain balance read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnchorObservation {
    pub block: u64,
    pub balance: U256,
}

/// One reconstruction-versus-chain comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnchorCheck {
    pub block: u64,
    pub derived: U256,
    pub observed: U256,
}

impl AnchorCheck {
    #[must_use]
    pub fn matches(&self) -> bool {
        self.derived == self.observed
    }
}

/// Why a reconstruction failed to reproduce chain state.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AnchorFailure {
    /// The balance grew at every sample while the transfer log showed no
    /// movement — the signature of a **rebasing** token, whose balance accrues
    /// without emitting `Transfer`.
    ///
    /// This is not a bug to fix but a class of asset that cannot be
    /// reconstructed from events at all. Aave's aTokens are the case that
    /// matters here: the flagship incentive campaign is denominated in
    /// `aEthUSDe`, so any attempt to verify it from transfer logs must refuse
    /// rather than report a flat balance as fact.
    Rebasing,
    /// The reconstruction underflowed, so the log was demonstrably incomplete.
    IncompleteLog,
    /// Derived and observed disagree for some other reason — a missed log, a
    /// bad decode, a gap in the fetched range.
    Divergent,
}

/// The outcome of anchoring a series.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnchorReport {
    pub checks: Vec<AnchorCheck>,
    /// Whether the log itself was self-consistent.
    pub underflowed: bool,
}

impl AnchorReport {
    /// Whether the reconstruction is usable.
    ///
    /// Requires at least one comparison: a series nothing was ever checked
    /// against has not been verified, and must not pass by vacuous truth.
    #[must_use]
    pub fn verified(&self) -> bool {
        !self.underflowed && !self.checks.is_empty() && self.checks.iter().all(AnchorCheck::matches)
    }

    /// Comparisons that failed, for reporting.
    #[must_use]
    pub fn mismatches(&self) -> Vec<&AnchorCheck> {
        self.checks
            .iter()
            .filter(|check| !check.matches())
            .collect()
    }

    /// Why verification failed, or `None` when it succeeded.
    ///
    /// Distinguishing rebasing from a plain divergence matters: one says the
    /// asset is outside what event reconstruction can express, the other says
    /// our fetch was wrong. They call for different responses.
    #[must_use]
    pub fn failure(&self) -> Option<AnchorFailure> {
        if self.underflowed {
            return Some(AnchorFailure::IncompleteLog);
        }
        if self.checks.is_empty() {
            return Some(AnchorFailure::Divergent);
        }
        let mismatches = self.mismatches();
        if mismatches.is_empty() {
            return None;
        }
        // Every sample observed above derived, and the derived series never
        // moved: balance accrued without transfers.
        let flat = self
            .checks
            .windows(2)
            .all(|pair| pair[0].derived == pair[1].derived);
        let all_grew = mismatches
            .iter()
            .all(|check| check.observed > check.derived);
        if flat && all_grew && mismatches.len() == self.checks.len() {
            return Some(AnchorFailure::Rebasing);
        }
        Some(AnchorFailure::Divergent)
    }
}

/// Compare a reconstruction against on-chain reads.
///
/// Observations at or before the series anchor are skipped: the anchor *is* an
/// on-chain read, so checking it against itself would be a tautology that
/// inflates the pass count without testing anything.
#[must_use]
pub fn verify(series: &BalanceSeries, observations: &[AnchorObservation]) -> AnchorReport {
    let mut checks: Vec<AnchorCheck> = observations
        .iter()
        .filter(|observation| observation.block > series.anchor_block)
        .map(|observation| AnchorCheck {
            block: observation.block,
            derived: series.balance_at(observation.block),
            observed: observation.balance,
        })
        .collect();
    checks.sort_by_key(|check| check.block);

    AnchorReport {
        checks,
        underflowed: series.underflowed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, I256};

    use crate::positions::series::BalanceChange;

    fn series(changes: Vec<(u64, i64)>) -> BalanceSeries {
        BalanceSeries::build(
            Address::repeat_byte(0x11),
            Address::repeat_byte(0x22),
            100,
            U256::from(1_000u64),
            changes
                .into_iter()
                .map(|(block, signed)| BalanceChange {
                    block,
                    log_index: 0,
                    signed: I256::try_from(signed).expect("i256"),
                })
                .collect(),
        )
    }

    fn observed(block: u64, balance: u64) -> AnchorObservation {
        AnchorObservation {
            block,
            balance: U256::from(balance),
        }
    }

    #[test]
    fn a_faithful_reconstruction_verifies() {
        let report = verify(
            &series(vec![(110, 500), (120, -200)]),
            &[observed(110, 1_500), observed(130, 1_300)],
        );
        assert!(report.verified());
        assert_eq!(report.checks.len(), 2);
    }

    #[test]
    fn a_single_missed_transfer_fails_the_anchor() {
        // The whole point: a log we never saw shows up here rather than as a
        // quietly wrong time-weighted average downstream.
        let report = verify(&series(vec![(110, 500)]), &[observed(110, 1_600)]);
        assert!(!report.verified());
        assert_eq!(report.mismatches().len(), 1);
        assert_eq!(report.mismatches()[0].derived, U256::from(1_500u64));
        assert_eq!(report.mismatches()[0].observed, U256::from(1_600u64));
    }

    #[test]
    fn equality_is_exact_not_approximate() {
        // One base unit out of 1,500 is ~0.07% — inside the tolerance Merkl's
        // own reconciliation would accept, and still a failure here.
        let report = verify(&series(vec![(110, 500)]), &[observed(110, 1_501)]);
        assert!(!report.verified());
    }

    #[test]
    fn an_unchecked_series_is_not_verified() {
        // Vacuous truth would be the easiest way for this invariant to become
        // worthless, so no observations means not verified.
        let report = verify(&series(vec![(110, 500)]), &[]);
        assert!(!report.verified());
        assert!(report.checks.is_empty());
    }

    #[test]
    fn observations_at_the_anchor_are_not_counted() {
        // The anchor is itself an on-chain read; comparing it to itself proves
        // nothing and would pad the pass count.
        let report = verify(&series(vec![(110, 500)]), &[observed(100, 1_000)]);
        assert!(report.checks.is_empty());
        assert!(!report.verified());
    }

    #[test]
    fn a_rebasing_token_is_identified_rather_than_called_divergent() {
        // aEthUSDe's real shape: no transfers, yet the balance grows at every
        // block from interest accrual. Note how small the relative drift is —
        // a tolerance-based check would wave this through.
        let flat = series(Vec::new());
        let report = verify(
            &flat,
            &[
                observed(110, 1_001),
                observed(120, 1_002),
                observed(130, 1_003),
            ],
        );
        assert!(!report.verified());
        assert_eq!(report.failure(), Some(AnchorFailure::Rebasing));
    }

    #[test]
    fn real_aethusde_accrual_is_caught_that_a_tolerance_would_wave_through() {
        // Measured on Ethereum mainnet, blocks 26033329..26033359: the top
        // recipient of the flagship Ethena/Aave campaign, holding aEthUSDe.
        // No transfers occurred, yet the balance grew at every block.
        //
        // The drift is ~1.1e19 on ~1.65e26 — about 0.0000000069%. Merkl's own
        // engine reconciles event-derived totals against chain state at a **1%**
        // tolerance, which would accept this without comment. Exact equality is
        // what turns it into a refusal, and that is the entire argument for
        // requiring it.
        let seed = U256::from_str_radix("165542384310613173760615209", 10).expect("seed");
        let flat = BalanceSeries::build(
            Address::repeat_byte(0x11),
            Address::repeat_byte(0x22),
            26_033_329,
            seed,
            Vec::new(),
        );
        let obs = |block: u64, balance: &str| AnchorObservation {
            block,
            balance: U256::from_str_radix(balance, 10).expect("balance"),
        };
        let report = verify(
            &flat,
            &[
                obs(26_033_336, "165542386956833027265547490"),
                obs(26_033_344, "165542389981084288414041525"),
                obs(26_033_351, "165542392627304141918973806"),
                obs(26_033_359, "165542395651555403067467841"),
            ],
        );

        assert!(!report.verified());
        assert_eq!(report.failure(), Some(AnchorFailure::Rebasing));

        // A 1%-tolerance check would have passed every one of these.
        for check in &report.checks {
            let drift = check.observed - check.derived;
            assert!(
                drift * U256::from(100u64) < check.derived,
                "drift is far inside a 1% tolerance, which is the point"
            );
        }
    }

    #[test]
    fn a_genuine_gap_is_divergent_not_rebasing() {
        // Balance moved and still disagrees: that is our fetch being wrong, not
        // the asset being unrepresentable.
        let report = verify(
            &series(vec![(110, 500), (120, -200)]),
            &[observed(110, 1_500), observed(130, 1_999)],
        );
        assert_eq!(report.failure(), Some(AnchorFailure::Divergent));
    }

    #[test]
    fn a_verified_reconstruction_has_no_failure() {
        let report = verify(&series(vec![(110, 500)]), &[observed(110, 1_500)]);
        assert!(report.verified());
        assert_eq!(report.failure(), None);
    }

    #[test]
    fn an_underflowed_series_never_verifies() {
        let broken = BalanceSeries::build(
            Address::repeat_byte(0x11),
            Address::repeat_byte(0x22),
            100,
            U256::from(10u64),
            vec![BalanceChange {
                block: 110,
                log_index: 0,
                signed: I256::try_from(-50).expect("i256"),
            }],
        );
        let report = verify(&broken, &[observed(110, 0)]);
        // Even though the derived and observed values agree at zero, the log
        // was demonstrably incomplete, so the series is not a measurement.
        assert!(report.checks[0].matches());
        assert!(!report.verified());
        assert_eq!(report.failure(), Some(AnchorFailure::IncompleteLog));
    }
}
