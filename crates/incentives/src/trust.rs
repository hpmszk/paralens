//! The trust boundary, as this crate uses it.
//!
//! This crate runs in two modes. **Derive** mode treats Merkl's computed reward
//! shares as a trusted input — cheap, and correct as long as the campaign's
//! scoring really is time-weighted-proportional. **Verify** mode treats those
//! same numbers as a claim under test, which means they may not be an input to
//! anything; using them would be assuming the conclusion.
//!
//! The mechanism lives in the verification kernel ([`paralens_verify::trust`]):
//! a [`Claimed`] value can be turned into a [`Derived`] one only by presenting
//! the authority its claimant names. This module supplies the Merkl half:
//!
//! * [`Merkl`] is the claimant. Its authority is [`ModeToken<Derive>`].
//! * [`ModeToken<Derive>`] cannot be constructed outside this crate. Only
//!   [`crate::run::derive`] and the cohort run may decide that a run trusts
//!   Merkl, so `claim.trust(&ModeToken::<Verify>::new())` is a type error.
//! * Handing out a [`ModeToken<Verify>`] is harmless by construction — it
//!   unlocks nothing — so that one is public.
//!
//! Because [`Merkl`]'s single `Claimant` impl is here, no other crate can add a
//! second way to unlock a Merkl claim.

use std::marker::PhantomData;

use crate::determinism::ContentId;

pub use paralens_verify::trust::{Bound, Claimant, Derived, Divergence, Lineage, Metric, Source};

/// Merkl, as a claimant: the party whose reward computations verify mode tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merkl;

impl Claimant for Merkl {
    /// Recorded in lineage as `trusted_merkl` — the exact bytes every run
    /// sealed before the kernel existed already carries.
    const NAME: &'static str = "merkl";
    type Authority = ModeToken<Derive>;
}

/// A value asserted by Merkl.
pub type Claimed<T> = paralens_verify::trust::Claimed<T, Merkl>;

mod sealed {
    pub trait Sealed {}
}

/// A run mode. Sealed: the set of modes is closed.
pub trait Mode: sealed::Sealed + Copy + 'static {
    const NAME: &'static str;
}

/// Merkl's outputs are trusted inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Derive;

/// Merkl's outputs are claims under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verify;

impl sealed::Sealed for Derive {}
impl Mode for Derive {
    const NAME: &'static str = "derive";
}
impl sealed::Sealed for Verify {}
impl Mode for Verify {
    const NAME: &'static str = "verify";
}

/// Proof that the caller is running in mode `M`.
///
/// The private `_seal` field blocks struct-literal construction from outside
/// this module.
#[derive(Debug)]
pub struct ModeToken<M: Mode> {
    _mode: PhantomData<M>,
    _seal: (),
}

impl<M: Mode> ModeToken<M> {
    #[must_use]
    pub fn mode_name(&self) -> &'static str {
        M::NAME
    }
}

impl ModeToken<Derive> {
    /// Mint the derive-mode capability. Crate-private on purpose: only
    /// [`crate::run::derive`] may decide that a run trusts Merkl, so neither
    /// tests nor `apps/cli` can forge one.
    pub(crate) fn mint() -> Self {
        Self {
            _mode: PhantomData,
            _seal: (),
        }
    }
}

impl ModeToken<Verify> {
    /// Verify-mode tokens are public because they grant nothing: [`Merkl`]'s
    /// authority is [`ModeToken<Derive>`], so this token cannot unlock
    /// `Claimed::trust`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            _mode: PhantomData,
            _seal: (),
        }
    }
}

impl Default for ModeToken<Verify> {
    fn default() -> Self {
        Self::new()
    }
}

/// Merkl-specific lineage queries and constructors.
pub trait MerklLineage {
    /// A value taken on trust from the Merkl snapshot `snapshot`.
    fn trusted_merkl(snapshot: ContentId) -> Self;

    /// Whether any input to this value was a trusted Merkl assertion.
    ///
    /// Invariant I8 uses this: a metric whose lineage says Merkl was trusted
    /// must never be presented as verification of Merkl.
    fn trusts_merkl(&self) -> bool;
}

impl MerklLineage for Lineage {
    fn trusted_merkl(snapshot: ContentId) -> Self {
        Lineage::trusted(Merkl::NAME, snapshot)
    }

    fn trusts_merkl(&self) -> bool {
        self.trusts(Merkl::NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn snapshot() -> ContentId {
        ContentId::from_raw("blake3:test")
    }

    #[test]
    fn trusting_a_claim_records_merkl_in_the_lineage() {
        let claim = Claimed::new(Decimal::from(7), snapshot());
        let derived = claim.trust(&ModeToken::<Derive>::mint());
        assert_eq!(*derived.value(), Decimal::from(7));
        assert!(derived.lineage().trusts_merkl());
        assert_eq!(derived.lineage(), &Lineage::trusted_merkl(snapshot()));
    }

    #[test]
    fn lineage_survives_combination() {
        // I8's guarantee: combining a Merkl-trusting value with a chain-derived
        // one must not launder the Merkl provenance away.
        let merkl = Claimed::new(Decimal::from(2), snapshot()).trust(&ModeToken::<Derive>::mint());
        let chain = Derived::exact(Decimal::from(3), Lineage::chain_state(1, 100));
        let product = merkl.zip(chain, Bound::combine, |a, b| a * b);
        assert_eq!(*product.value(), Decimal::from(6));
        assert!(product.lineage().trusts_merkl());
        assert_eq!(product.lineage().sources().count(), 2);
    }

    #[test]
    fn chain_only_lineage_does_not_trust_merkl() {
        let chain = Derived::exact(Decimal::ONE, Lineage::chain_state(1, 100));
        assert!(!chain.lineage().trusts_merkl());
    }

    #[test]
    fn merkl_lineage_serializes_as_it_always_has() {
        // Every stored run that trusted Merkl hashes these bytes.
        let value = serde_json::to_value(Lineage::trusted_merkl(snapshot())).expect("serialize");
        assert_eq!(
            value,
            serde_json::json!({"sources": [{"kind": "trusted_merkl", "snapshot": "blake3:test"}]})
        );
    }
}
