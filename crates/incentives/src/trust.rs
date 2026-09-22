//! The trust boundary.
//!
//! This crate runs in two modes. **Derive** mode treats Merkl's computed reward
//! shares as a trusted input — cheap, and correct as long as the campaign's
//! scoring really is time-weighted-proportional. **Verify** mode treats those
//! same numbers as a claim under test, which means they may not be an input to
//! anything; using them would be assuming the conclusion.
//!
//! Sharing one codebase between those modes is only safe if a Merkl number is
//! *structurally incapable* of reaching verify-mode derivation. That is what
//! this module provides:
//!
//! * [`Claimed<T>`] wraps a Merkl assertion. It has no `Deref`, no
//!   `into_inner`, no arithmetic, and no `Deserialize` — the only ways out are
//!   [`Claimed::compare`] (which returns a comparison, not the value) and
//!   [`Claimed::trust`].
//! * [`Claimed::trust`] demands a [`ModeToken<M>`] where `M: TrustsMerkl`.
//!   Only [`Derive`] implements that marker, so the same call in verify mode is
//!   a compile error, not a code-review finding.
//! * [`ModeToken<Derive>`] cannot be constructed outside this crate. Handing out
//!   a [`ModeToken<Verify>`] is harmless by construction — it unlocks nothing —
//!   so that one is public.
//!
//! Derived values carry their own provenance: [`Derived<T>`] holds the value,
//! its [`Lineage`], and its [`Bound`] together. There is no `into_inner`;
//! tearing a number away from its provenance takes [`Derived::parts`], a
//! three-binding destructure that is easy to grep for.

use std::collections::BTreeSet;
use std::marker::PhantomData;

use crate::determinism::ContentId;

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

/// Modes in which a Merkl assertion may legitimately become an input.
///
/// Implemented for [`Derive`] and only for [`Derive`]. This is the marker that
/// makes [`Claimed::trust`] fail to compile in verify mode.
pub trait TrustsMerkl: Mode {}
impl TrustsMerkl for Derive {}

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
    /// Verify-mode tokens are public because they grant nothing: [`Verify`]
    /// does not implement [`TrustsMerkl`], so this token cannot unlock
    /// [`Claimed::trust`].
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

/// A value asserted by Merkl.
///
/// `Serialize` so a claim can be rendered as evidence; deliberately **not**
/// `Deserialize`, so a claim cannot be round-tripped through JSON into
/// something that looks derived.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Claimed<T> {
    value: T,
    source: ContentId,
}

impl<T> Claimed<T> {
    #[must_use]
    pub fn new(value: T, source: ContentId) -> Self {
        Self { value, source }
    }

    #[must_use]
    pub fn source(&self) -> &ContentId {
        &self.source
    }

    /// Compare this claim against an independently derived value.
    ///
    /// Returns the comparison rather than the operands, so a claim cannot be
    /// laundered into a derivation by way of a "comparison".
    #[must_use]
    pub fn compare(&self, derived: &Derived<T>) -> Divergence
    where
        T: Metric,
    {
        Divergence {
            claimed: self.value.as_f64_for_report(),
            derived: derived.value.as_f64_for_report(),
            delta: self.value.signed_delta_from(&derived.value),
        }
    }

    /// Convert a claim into a derived value, consuming the derive-mode
    /// capability as proof that trusting Merkl is legitimate here.
    ///
    /// The resulting [`Lineage`] records [`Source::TrustedMerkl`], so anything
    /// computed from it reports — permanently and in the artifact — that Merkl
    /// was trusted.
    #[must_use]
    pub fn trust<M: TrustsMerkl>(self, _capability: &ModeToken<M>) -> Derived<T> {
        Derived {
            value: self.value,
            lineage: Lineage::trusted_merkl(self.source),
            bound: Bound::Exact,
        }
    }
}

/// A numeric type that can be compared across the claim/derivation boundary.
pub trait Metric {
    fn as_f64_for_report(&self) -> f64;
    fn signed_delta_from(&self, other: &Self) -> f64;
}

impl Metric for rust_decimal::Decimal {
    fn as_f64_for_report(&self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        self.to_f64().unwrap_or(f64::NAN)
    }

    fn signed_delta_from(&self, other: &Self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        (self - other).to_f64().unwrap_or(f64::NAN)
    }
}

/// The result of comparing a claim against a derivation.
///
/// `f64` is acceptable here and nowhere else: this is a report-only artifact,
/// never an input to further computation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Divergence {
    pub claimed: f64,
    pub derived: f64,
    pub delta: f64,
}

/// Where a derived value's inputs came from.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// Merkl asserted it and the run chose to trust that assertion.
    TrustedMerkl { snapshot: ContentId },
    /// Read from chain state at a specific block.
    ChainState { chain_id: u64, block: u64 },
    /// A pinned price snapshot.
    PinnedPrice { snapshot_id: String },
    /// A compile-time constant, e.g. seconds per year.
    Constant,
}

/// The full provenance of a derived value: every source that fed into it.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Lineage {
    sources: BTreeSet<Source>,
}

impl Lineage {
    #[must_use]
    pub fn trusted_merkl(snapshot: ContentId) -> Self {
        Self {
            sources: BTreeSet::from([Source::TrustedMerkl { snapshot }]),
        }
    }

    #[must_use]
    pub fn chain_state(chain_id: u64, block: u64) -> Self {
        Self {
            sources: BTreeSet::from([Source::ChainState { chain_id, block }]),
        }
    }

    #[must_use]
    pub fn constant() -> Self {
        Self {
            sources: BTreeSet::from([Source::Constant]),
        }
    }

    #[must_use]
    pub fn merged(left: &Self, right: &Self) -> Self {
        let mut sources = left.sources.clone();
        sources.extend(right.sources.iter().cloned());
        Self { sources }
    }

    /// Whether any input to this value was a trusted Merkl assertion.
    ///
    /// Invariant I8 uses this: a metric whose lineage says Merkl was trusted
    /// must never be presented as verification of Merkl.
    #[must_use]
    pub fn trusts_merkl(&self) -> bool {
        self.sources
            .iter()
            .any(|source| matches!(source, Source::TrustedMerkl { .. }))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn sources(&self) -> impl Iterator<Item = &Source> {
        self.sources.iter()
    }
}

/// Which direction a value may be wrong in.
///
/// Carried with the number rather than noted in prose, because the whole point
/// of this product is not printing a bounded quantity as if it were a point
/// estimate.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Bound {
    /// The true value equals this one.
    #[default]
    Exact,
    /// The true value is at most this one.
    Upper,
    /// The true value is at least this one.
    Lower,
    /// The error is two-sided or of unknown direction.
    Unknown,
}

impl Bound {
    /// The bound on `1/x` given the bound on `x`: an upper bound on a
    /// denominator becomes a lower bound on the quotient.
    #[must_use]
    pub fn flip(self) -> Self {
        match self {
            Self::Exact => Self::Exact,
            Self::Upper => Self::Lower,
            Self::Lower => Self::Upper,
            Self::Unknown => Self::Unknown,
        }
    }

    /// The bound on a sum or product of two non-negative quantities. Bounds in
    /// the same direction survive; mixed directions collapse to `Unknown`.
    #[must_use]
    pub fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Exact, other) | (other, Self::Exact) => other,
            (Self::Upper, Self::Upper) => Self::Upper,
            (Self::Lower, Self::Lower) => Self::Lower,
            _ => Self::Unknown,
        }
    }

    /// The bound on `num / den`.
    #[must_use]
    pub fn ratio(num: Self, den: Self) -> Self {
        num.combine(den.flip())
    }
}

/// A value this crate computed, inseparable from its provenance and bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Derived<T> {
    value: T,
    lineage: Lineage,
    bound: Bound,
}

impl<T> Derived<T> {
    #[must_use]
    pub fn exact(value: T, lineage: Lineage) -> Self {
        Self {
            value,
            lineage,
            bound: Bound::Exact,
        }
    }

    #[must_use]
    pub fn bounded(value: T, lineage: Lineage, bound: Bound) -> Self {
        Self {
            value,
            lineage,
            bound,
        }
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    #[must_use]
    pub fn lineage(&self) -> &Lineage {
        &self.lineage
    }

    #[must_use]
    pub fn bound(&self) -> Bound {
        self.bound
    }

    /// Weaken (or restate) the bound, keeping value and lineage.
    #[must_use]
    pub fn with_bound(self, bound: Bound) -> Self {
        Self { bound, ..self }
    }

    /// Transform the value, stating how the transform affects the bound.
    #[must_use]
    pub fn map<U>(self, bound: Bound, f: impl FnOnce(T) -> U) -> Derived<U> {
        Derived {
            value: f(self.value),
            lineage: self.lineage,
            bound: self.bound.combine(bound),
        }
    }

    /// Combine two derived values. The only combinator — merging lineage and
    /// resolving the bound cannot be skipped.
    #[must_use]
    pub fn zip<U, V>(
        self,
        other: Derived<U>,
        bound_of: fn(Bound, Bound) -> Bound,
        f: impl FnOnce(T, U) -> V,
    ) -> Derived<V> {
        Derived {
            value: f(self.value, other.value),
            lineage: Lineage::merged(&self.lineage, &other.lineage),
            bound: bound_of(self.bound, other.bound),
        }
    }

    /// Explicit teardown. There is deliberately no `into_inner`: discarding
    /// provenance should be a three-binding destructure you can grep for.
    #[must_use]
    pub fn parts(self) -> (T, Lineage, Bound) {
        (self.value, self.lineage, self.bound)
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
    fn bound_algebra_matches_the_arithmetic() {
        assert_eq!(Bound::Upper.flip(), Bound::Lower);
        assert_eq!(Bound::Exact.flip(), Bound::Exact);
        assert_eq!(Bound::Unknown.flip(), Bound::Unknown);

        assert_eq!(Bound::Exact.combine(Bound::Upper), Bound::Upper);
        assert_eq!(Bound::Upper.combine(Bound::Upper), Bound::Upper);
        // Mixed directions carry no usable guarantee.
        assert_eq!(Bound::Upper.combine(Bound::Lower), Bound::Unknown);
        assert_eq!(Bound::Unknown.combine(Bound::Exact), Bound::Unknown);

        // A lower-bounded numerator over an upper-bounded denominator is a
        // lower bound on the quotient.
        assert_eq!(Bound::ratio(Bound::Lower, Bound::Upper), Bound::Lower);
        // R11 -> R13: gross is a lower bound, so effective cost is an upper one.
        assert_eq!(Bound::ratio(Bound::Exact, Bound::Lower), Bound::Upper);
    }

    #[test]
    fn map_composes_bounds_rather_than_replacing_them() {
        let value = Derived::bounded(Decimal::from(4), Lineage::constant(), Bound::Upper);
        let mapped = value.map(Bound::Exact, |v| v * Decimal::TWO);
        assert_eq!(mapped.bound(), Bound::Upper);
    }

    #[test]
    fn compare_reports_both_sides_and_the_delta() {
        let claim = Claimed::new(Decimal::new(30, 2), snapshot());
        let derived = Derived::exact(Decimal::new(25, 2), Lineage::chain_state(1, 1));
        let divergence = claim.compare(&derived);
        assert!((divergence.claimed - 0.30).abs() < 1e-12);
        assert!((divergence.derived - 0.25).abs() < 1e-12);
        assert!((divergence.delta - 0.05).abs() < 1e-12);
    }
}
