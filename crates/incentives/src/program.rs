//! Programs: the unit a sponsor reads.
//!
//! A program is a curated set of Merkl opportunities funded by one sponsor. It
//! cannot be derived from a run, because the sponsor is not the venue: Ethena's
//! campaigns sit on Aave and on Morpho, and nothing in a sealed report says who
//! paid for it. So a program lives *beside* the runs, keyed by a slug, and is
//! never a field on the artifact — adding one would change every run id for a
//! fact that is not an input to any metric.
//!
//! A program names **opportunities**, not campaigns. Merkl runs an opportunity
//! as a series of weekly campaigns; naming the opportunity means each new week
//! joins the program without an edit.
//!
//! ## Access
//!
//! A program is read with a share key handed to the sponsor as a link. Only the
//! blake3 hash of the key is stored, and comparison goes through
//! [`blake3::Hash`]'s constant-time equality. [`Scope`] is what a request
//! resolves to once its key is checked, and is the one place that decides
//! which runs a reader may see.

use crate::report::artifact::RunSummary;

/// Subdomains that can never name a program, because `<slug>.paralens.ai` is
/// how a program is served and these hosts already mean something.
pub const RESERVED_SLUGS: &[&str] = &[
    "www",
    "api",
    "app",
    "docs",
    "staging",
    "admin",
    "incentives",
    "p",
    "mail",
    "status",
];

const SLUG_MAX: usize = 40;
const KEY_BYTES: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProgramError {
    #[error(
        "invalid program slug {0:?}: use 2-40 of a-z, 0-9 and '-', not starting or ending with '-'"
    )]
    InvalidSlug(String),
    #[error("program slug {0:?} is reserved")]
    ReservedSlug(String),
    #[error("a program needs a name")]
    MissingName,
    #[error("a program needs at least one opportunity id")]
    NoOpportunities,
    #[error("could not generate a share key: {0}")]
    Entropy(String),
}

/// Who a program's link is written for.
///
/// The access model is the same for both — a share key over a curated set of
/// opportunities — but the reader is not. A sponsor asks what *their* spend
/// bought. A platform (the distributor the campaigns run on) asks what the
/// book as a whole shows about its engine and its sponsors' outcomes, so its
/// view is written across opportunities and never names a sponsor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Sponsor,
    Platform,
}

impl Audience {
    fn is_sponsor(&self) -> bool {
        *self == Self::Sponsor
    }
}

/// A sponsor's program, as stored.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Program {
    pub slug: String,
    pub name: String,
    /// Merkl opportunity ids, sorted and de-duplicated.
    pub opportunity_ids: Vec<String>,
    /// `blake3:<hex>` of the share key. The key itself is never stored.
    pub key_hash: String,
    /// Absent on every program stored before platforms existed, which were all
    /// sponsors; skipped when default so their stored form is unchanged.
    #[serde(default, skip_serializing_if = "Audience::is_sponsor")]
    pub audience: Audience,
}

/// A program as a reader may see it: everything but the key hash.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgramInfo {
    pub slug: String,
    pub name: String,
    pub opportunity_ids: Vec<String>,
    #[serde(default)]
    pub audience: Audience,
}

impl Program {
    /// Create a program and its first share key. The key is returned once and
    /// cannot be recovered from the program afterwards.
    ///
    /// # Errors
    /// Returns [`ProgramError`] for an invalid or reserved slug, an empty name
    /// or opportunity list, or when the OS cannot supply entropy.
    pub fn create(
        slug: &str,
        name: &str,
        opportunity_ids: impl IntoIterator<Item = String>,
    ) -> Result<(Self, String), ProgramError> {
        validate_slug(slug)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(ProgramError::MissingName);
        }
        let mut program = Self {
            slug: slug.to_string(),
            name: name.to_string(),
            opportunity_ids: Vec::new(),
            key_hash: String::new(),
            audience: Audience::Sponsor,
        };
        program.set_opportunities(opportunity_ids)?;
        let key = program.rotate_key()?;
        Ok((program, key))
    }

    /// Replace the opportunity list.
    ///
    /// # Errors
    /// Returns [`ProgramError::NoOpportunities`] when the list is empty.
    pub fn set_opportunities(
        &mut self,
        opportunity_ids: impl IntoIterator<Item = String>,
    ) -> Result<(), ProgramError> {
        let mut ids: Vec<String> = opportunity_ids
            .into_iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Err(ProgramError::NoOpportunities);
        }
        self.opportunity_ids = ids;
        Ok(())
    }

    /// Issue a new share key, invalidating the previous one.
    ///
    /// # Errors
    /// Returns [`ProgramError::Entropy`] when the OS cannot supply randomness.
    pub fn rotate_key(&mut self) -> Result<String, ProgramError> {
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::getrandom(&mut bytes)
            .map_err(|error| ProgramError::Entropy(error.to_string()))?;
        let key = hex::encode(bytes);
        self.key_hash = hash_key(&key);
        Ok(key)
    }

    /// Whether `key` is this program's current share key. Constant-time in the
    /// key's content; a malformed stored hash accepts nothing.
    #[must_use]
    pub fn accepts(&self, key: &str) -> bool {
        let Some(stored) = self
            .key_hash
            .strip_prefix("blake3:")
            .and_then(|hex| blake3::Hash::from_hex(hex).ok())
        else {
            return false;
        };
        stored == blake3::hash(key.as_bytes())
    }

    #[must_use]
    pub fn includes(&self, opportunity_id: &str) -> bool {
        self.opportunity_ids
            .binary_search_by(|id| id.as_str().cmp(opportunity_id))
            .is_ok()
    }

    #[must_use]
    pub fn info(&self) -> ProgramInfo {
        ProgramInfo {
            slug: self.slug.clone(),
            name: self.name.clone(),
            opportunity_ids: self.opportunity_ids.clone(),
            audience: self.audience,
        }
    }
}

/// `blake3:<hex>` of a share key, the form stored in [`Program::key_hash`].
#[must_use]
pub fn hash_key(key: &str) -> String {
    format!("blake3:{}", blake3::hash(key.as_bytes()).to_hex())
}

/// Check that `slug` can be served as `<slug>.paralens.ai`: a DNS label of
/// lowercase letters, digits and inner hyphens, and not a reserved host.
///
/// # Errors
/// Returns [`ProgramError::InvalidSlug`] or [`ProgramError::ReservedSlug`].
pub fn validate_slug(slug: &str) -> Result<(), ProgramError> {
    let valid_chars = slug
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if slug.len() < 2
        || slug.len() > SLUG_MAX
        || !valid_chars
        || slug.starts_with('-')
        || slug.ends_with('-')
    {
        return Err(ProgramError::InvalidSlug(slug.to_string()));
    }
    if RESERVED_SLUGS.contains(&slug) {
        return Err(ProgramError::ReservedSlug(slug.to_string()));
    }
    Ok(())
}

/// What a request may read, once its credentials are checked.
///
/// Every read path filters through this one type, so a share key for one
/// program can never surface another program's runs by choosing a different
/// route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The operator: every run in the store.
    All,
    /// A sponsor holding this program's share key.
    Program(Program),
}

impl Scope {
    #[must_use]
    pub fn admits(&self, run: &RunSummary) -> bool {
        self.admits_opportunity(&run.campaign.opportunity_id)
    }

    #[must_use]
    pub fn admits_opportunity(&self, opportunity_id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Program(program) => program.includes(opportunity_id),
        }
    }

    /// Whether a campaign is readable, judged by the opportunity its runs
    /// declare. Cohort reports carry only a campaign id, so they are admitted
    /// through the runs of the same campaign; a campaign with no run in
    /// `listing` is admitted only to the operator.
    #[must_use]
    pub fn admits_campaign(&self, campaign_id: &str, listing: &[RunSummary]) -> bool {
        match self {
            Self::All => true,
            Self::Program(_) => listing.iter().any(|run| {
                run.campaign.campaign_id.eq_ignore_ascii_case(campaign_id) && self.admits(run)
            }),
        }
    }

    #[must_use]
    pub fn program(&self) -> Option<&Program> {
        match self {
            Self::All => None,
            Self::Program(program) => Some(program),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn a_created_program_accepts_its_key_and_nothing_else() {
        let (program, key) = Program::create("ethena", "Ethena", ids(&["2", "1"])).expect("create");
        assert!(program.accepts(&key));
        assert!(!program.accepts(""));
        assert!(!program.accepts(&format!("{key}0")));
        assert!(
            !program.key_hash.contains(&key),
            "the key itself is never stored"
        );
        assert_eq!(program.opportunity_ids, ids(&["1", "2"]));
    }

    #[test]
    fn rotating_invalidates_the_previous_key() {
        let (mut program, old) = Program::create("ethena", "Ethena", ids(&["1"])).expect("create");
        let new = program.rotate_key().expect("rotate");
        assert_ne!(old, new);
        assert!(program.accepts(&new));
        assert!(!program.accepts(&old));
    }

    #[test]
    fn a_malformed_stored_hash_accepts_nothing() {
        let (mut program, key) = Program::create("ethena", "Ethena", ids(&["1"])).expect("create");
        program.key_hash = "sha256:whatever".into();
        assert!(!program.accepts(&key));
    }

    #[test]
    fn slugs_must_be_dns_labels_and_not_reserved_hosts() {
        for good in ["ethena", "aave-v4", "a1"] {
            assert!(validate_slug(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "e",
            "Ethena",
            "-eth",
            "eth-",
            "eth.na",
            "eth_na",
            &"x".repeat(41),
        ] {
            assert!(
                matches!(validate_slug(bad), Err(ProgramError::InvalidSlug(_))),
                "{bad}"
            );
        }
        for reserved in ["www", "api", "docs", "incentives"] {
            assert!(matches!(
                validate_slug(reserved),
                Err(ProgramError::ReservedSlug(_))
            ));
        }
    }

    #[test]
    fn a_program_needs_a_name_and_an_opportunity() {
        assert_eq!(
            Program::create("ethena", "  ", ids(&["1"])).unwrap_err(),
            ProgramError::MissingName
        );
        assert_eq!(
            Program::create("ethena", "Ethena", ids(&[" "])).unwrap_err(),
            ProgramError::NoOpportunities
        );
    }
}
