//! The trust boundary: what someone asserts versus what was re-derived.
//!
//! A measurement is worth something only if a claim under test can never
//! silently become an input to the derivation that tests it — using it would
//! be assuming the conclusion. This module makes that a type error:
//!
//! * [`Claimed<T, C>`] wraps an assertion made by claimant `C` (a distributor,
//!   an issuer, an oracle, an agent's stated intent). It has no `Deref`, no
//!   `into_inner`, no arithmetic and no `Deserialize`. The only ways out are
//!   [`Claimed::compare`], which yields a [`Divergence`] rather than the value,
//!   and [`Claimed::trust`].
//! * [`Claimed::trust`] demands a `&C::Authority`. The claimant's single
//!   [`Claimant`] impl fixes that type, and the crate that defines the claimant
//!   decides who may construct one. The incentives crate, for example, makes
//!   Merkl's authority a derive-mode token that only its own run code can mint,
//!   so trusting Merkl in verify mode does not compile.
//! * Trusting is recorded, permanently: the result's [`Lineage`] carries
//!   [`Source::TrustedClaim`] naming the claimant, and no combinator drops it.
//!
//! Derived values carry their provenance: [`Derived<T>`] holds the value, its
//! [`Lineage`] and its [`Bound`] together. Tearing a number away from them
//! takes [`Derived::parts`], a three-binding destructure that is easy to grep.

use std::collections::BTreeSet;
use std::marker::PhantomData;

use serde::de::Error as _;
use serde::ser::SerializeMap;

use crate::determinism::ContentId;

/// A party whose assertions a measurement may check, or may choose to trust.
///
/// Each claimant names the one type that unlocks trusting it. Because a type
/// has exactly one `Claimant` impl, and it lives with the type, no other crate
/// can add a second way in.
pub trait Claimant: Copy + Eq + std::fmt::Debug + 'static {
    /// Stable name recorded in lineage as `trusted_<NAME>`. Lowercase ASCII
    /// letters, digits and `_`; it becomes part of every sealed hash that
    /// trusted this claimant, so it must never change once used.
    const NAME: &'static str;

    /// The capability that proves trusting this claimant is legitimate here.
    type Authority;
}

/// A value asserted by claimant `C`.
///
/// `Serialize` so a claim can be rendered as evidence; deliberately **not**
/// `Deserialize`, so a claim cannot be round-tripped through JSON into
/// something that looks derived.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(bound(serialize = "T: serde::Serialize"))]
pub struct Claimed<T, C: Claimant> {
    value: T,
    source: ContentId,
    #[serde(skip)]
    _claimant: PhantomData<fn() -> C>,
}

impl<T, C: Claimant> Claimed<T, C> {
    #[must_use]
    pub fn new(value: T, source: ContentId) -> Self {
        Self {
            value,
            source,
            _claimant: PhantomData,
        }
    }

    /// The archived input the claim was read from.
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

    /// Convert a claim into a derived value, presenting the claimant's
    /// authority as proof that trusting it is legitimate here.
    ///
    /// The resulting [`Lineage`] records [`Source::TrustedClaim`], so anything
    /// computed from it reports — permanently and in the artifact — that the
    /// claimant was trusted.
    #[must_use]
    pub fn trust(self, _authority: &C::Authority) -> Derived<T> {
        Derived {
            value: self.value,
            lineage: Lineage::trusted(C::NAME, self.source),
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
///
/// Serialized as an internally tagged object, `{"kind": …, …}`. A trusted
/// claim's kind is `trusted_<claimant>`, which is byte-identical to the
/// `trusted_merkl` variant this enum had before claimants were generic, so
/// every lineage already sealed into a stored run still hashes the same.
///
/// Variant order is the sort order inside a [`Lineage`], and a lineage is
/// hashed as a sorted list: never reorder these variants.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A claimant asserted it and the run chose to trust that assertion.
    TrustedClaim {
        claimant: String,
        snapshot: ContentId,
    },
    /// Read from chain state at a specific block.
    ChainState { chain_id: u64, block: u64 },
    /// A pinned price snapshot.
    PinnedPrice { snapshot_id: String },
    /// A compile-time constant, e.g. seconds per year.
    Constant,
}

const TRUSTED_PREFIX: &str = "trusted_";

fn valid_claimant_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

impl serde::Serialize for Source {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::TrustedClaim { claimant, snapshot } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", &format!("{TRUSTED_PREFIX}{claimant}"))?;
                map.serialize_entry("snapshot", snapshot)?;
                map.end()
            }
            Self::ChainState { chain_id, block } => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("kind", "chain_state")?;
                map.serialize_entry("chain_id", chain_id)?;
                map.serialize_entry("block", block)?;
                map.end()
            }
            Self::PinnedPrice { snapshot_id } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", "pinned_price")?;
                map.serialize_entry("snapshot_id", snapshot_id)?;
                map.end()
            }
            Self::Constant => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("kind", "constant")?;
                map.end()
            }
        }
    }
}

impl<'de> serde::Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Wire {
            kind: String,
            #[serde(default)]
            snapshot: Option<ContentId>,
            #[serde(default)]
            chain_id: Option<u64>,
            #[serde(default)]
            block: Option<u64>,
            #[serde(default)]
            snapshot_id: Option<String>,
        }

        let wire = Wire::deserialize(deserializer)?;
        match wire.kind.as_str() {
            "chain_state" => Ok(Self::ChainState {
                chain_id: wire
                    .chain_id
                    .ok_or_else(|| D::Error::missing_field("chain_id"))?,
                block: wire.block.ok_or_else(|| D::Error::missing_field("block"))?,
            }),
            "pinned_price" => Ok(Self::PinnedPrice {
                snapshot_id: wire
                    .snapshot_id
                    .ok_or_else(|| D::Error::missing_field("snapshot_id"))?,
            }),
            "constant" => Ok(Self::Constant),
            kind => match kind.strip_prefix(TRUSTED_PREFIX) {
                Some(claimant) if valid_claimant_name(claimant) => Ok(Self::TrustedClaim {
                    claimant: claimant.to_string(),
                    snapshot: wire
                        .snapshot
                        .ok_or_else(|| D::Error::missing_field("snapshot"))?,
                }),
                _ => Err(D::Error::unknown_variant(
                    kind,
                    &[
                        "trusted_<claimant>",
                        "chain_state",
                        "pinned_price",
                        "constant",
                    ],
                )),
            },
        }
    }
}

/// The full provenance of a derived value: every source that fed into it.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Lineage {
    sources: BTreeSet<Source>,
}

impl Lineage {
    /// A value taken on trust from `claimant`'s assertion in `snapshot`.
    ///
    /// # Panics
    /// When `claimant` is not a valid claimant name (see [`Claimant::NAME`]):
    /// an invalid name would seal a lineage that cannot be read back.
    #[must_use]
    pub fn trusted(claimant: &str, snapshot: ContentId) -> Self {
        assert!(
            valid_claimant_name(claimant),
            "invalid claimant name {claimant:?}: use lowercase ASCII, digits and _"
        );
        Self {
            sources: BTreeSet::from([Source::TrustedClaim {
                claimant: claimant.to_string(),
                snapshot,
            }]),
        }
    }

    #[must_use]
    pub fn chain_state(chain_id: u64, block: u64) -> Self {
        Self {
            sources: BTreeSet::from([Source::ChainState { chain_id, block }]),
        }
    }

    #[must_use]
    pub fn pinned_price(snapshot_id: impl Into<String>) -> Self {
        Self {
            sources: BTreeSet::from([Source::PinnedPrice {
                snapshot_id: snapshot_id.into(),
            }]),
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

    /// Whether any input to this value was a trusted assertion by `claimant`.
    ///
    /// A value that trusted a claimant must never be presented as verifying
    /// that claimant.
    #[must_use]
    pub fn trusts(&self, claimant: &str) -> bool {
        self.sources.iter().any(|source| {
            matches!(source, Source::TrustedClaim { claimant: name, .. } if name == claimant)
        })
    }

    /// Whether any input to this value was taken on trust from anyone.
    #[must_use]
    pub fn trusts_any_claim(&self) -> bool {
        self.sources
            .iter()
            .any(|source| matches!(source, Source::TrustedClaim { .. }))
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
/// of a measurement is not printing a bounded quantity as if it were a point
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

/// A computed value, inseparable from its provenance and bound.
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

    /// A claimant whose authority anyone can construct — fine for tests, and a
    /// reminder that the safety of a claimant is chosen by its defining crate.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Issuer;
    struct IssuerKey;
    impl Claimant for Issuer {
        const NAME: &'static str = "issuer";
        type Authority = IssuerKey;
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Merkl;
    impl Claimant for Merkl {
        const NAME: &'static str = "merkl";
        type Authority = ();
    }

    fn snapshot() -> ContentId {
        ContentId::from_raw("blake3:test")
    }

    #[test]
    fn trusting_a_claim_records_the_claimant_in_the_lineage() {
        let claim = Claimed::<_, Issuer>::new(Decimal::from(7), snapshot());
        let derived = claim.trust(&IssuerKey);
        assert_eq!(*derived.value(), Decimal::from(7));
        assert!(derived.lineage().trusts("issuer"));
        assert!(!derived.lineage().trusts("merkl"));
        assert!(derived.lineage().trusts_any_claim());
    }

    #[test]
    fn lineage_survives_combination() {
        // Combining a trusted value with a chain-derived one must not launder
        // the trust away.
        let trusted = Claimed::<_, Issuer>::new(Decimal::from(2), snapshot()).trust(&IssuerKey);
        let chain = Derived::exact(Decimal::from(3), Lineage::chain_state(1, 100));
        let product = trusted.zip(chain, Bound::combine, |a, b| a * b);
        assert_eq!(*product.value(), Decimal::from(6));
        assert!(product.lineage().trusts("issuer"));
        assert_eq!(product.lineage().sources().count(), 2);
    }

    #[test]
    fn chain_only_lineage_trusts_nobody() {
        let chain = Derived::exact(Decimal::ONE, Lineage::chain_state(1, 100));
        assert!(!chain.lineage().trusts_any_claim());
    }

    /// The bytes every lineage sealed before claimants were generic depends on.
    /// If this changes, every stored run that trusted Merkl stops verifying.
    #[test]
    fn source_wire_format_is_unchanged() {
        let lineage = Lineage::merged(
            &Lineage::merged(
                &Claimed::<_, Merkl>::new(1u8, ContentId::from_raw("blake3:s"))
                    .trust(&())
                    .parts()
                    .1,
                &Lineage::chain_state(8453, 7),
            ),
            &Lineage::merged(&Lineage::pinned_price("p1"), &Lineage::constant()),
        );
        let value = serde_json::to_value(&lineage).expect("serialize");
        assert_eq!(
            value,
            serde_json::json!({"sources": [
                {"kind": "trusted_merkl", "snapshot": "blake3:s"},
                {"kind": "chain_state", "chain_id": 8453, "block": 7},
                {"kind": "pinned_price", "snapshot_id": "p1"},
                {"kind": "constant"},
            ]})
        );
        let back: Lineage = serde_json::from_value(value).expect("deserialize");
        assert_eq!(back, lineage);
    }

    #[test]
    fn source_rejects_malformed_kinds() {
        for bad in [
            serde_json::json!({"kind": "trusted_", "snapshot": "blake3:s"}),
            serde_json::json!({"kind": "trusted_Merkl", "snapshot": "blake3:s"}),
            serde_json::json!({"kind": "trusted_merkl"}),
            serde_json::json!({"kind": "chain_state", "chain_id": 1}),
            serde_json::json!({"kind": "guessed"}),
        ] {
            assert!(
                serde_json::from_value::<Source>(bad.clone()).is_err(),
                "accepted {bad}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "invalid claimant name")]
    fn invalid_claimant_names_are_refused_at_construction() {
        let _ = Lineage::trusted("Not Valid", snapshot());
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
        let claim = Claimed::<_, Issuer>::new(Decimal::new(30, 2), snapshot());
        let derived = Derived::exact(Decimal::new(25, 2), Lineage::chain_state(1, 1));
        let divergence = claim.compare(&derived);
        assert!((divergence.claimed - 0.30).abs() < 1e-12);
        assert!((divergence.derived - 0.25).abs() < 1e-12);
        assert!((divergence.delta - 0.05).abs() < 1e-12);
    }
}
