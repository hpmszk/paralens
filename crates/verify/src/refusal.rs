//! Typed refusals.
//!
//! A refusal is not an error: it is a coexisting output saying *this particular
//! number has no sound basis, and here is why*. Operations that can partially
//! succeed return `(Vec<Ok>, Vec<Refusal>)` rather than `Result`, so a
//! measurement with one unpriced asset still yields every figure that does not
//! depend on it.
//!
//! The discipline this encodes: a partial answer with an honest gap is correct;
//! a complete answer containing a guess is not.
//!
//! The reason and subject vocabularies belong to each product (`R` and `S`);
//! the kernel fixes the shape, so every product's refusals render, sort and
//! seal the same way.

/// One withheld figure, with the reason and enough detail to act on it.
///
/// `R` should be a closed, `Copy + Ord` enum whose declaration order is stable:
/// sealed artifacts sort refusals by reason before hashing, so reordering its
/// variants changes the hash of every stored artifact that carries more than
/// one refusal.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Refusal<R, S> {
    pub reason: R,
    pub subject: Option<S>,
    pub details: Option<String>,
}

impl<R, S> Refusal<R, S> {
    /// A refusal with a caller-supplied explanation.
    #[must_use]
    pub fn new(reason: R, subject: Option<S>, details: impl Into<String>) -> Self {
        Self {
            reason,
            subject,
            details: Some(details.into()),
        }
    }

    /// One-line rendering for reports: `Reason: details`.
    #[must_use]
    pub fn display_line(&self) -> String
    where
        R: std::fmt::Debug,
    {
        match &self.details {
            Some(details) => format!("{:?}: {details}", self.reason),
            None => format!("{:?}", self.reason),
        }
    }

    /// The order sealed artifacts store refusals in: by reason, then subject.
    ///
    /// Inputs arrive from paginated responses and concurrent reads, so an
    /// unsorted list would hash differently run to run while describing the
    /// same thing.
    pub fn sort_for_seal(refusals: &mut [Self])
    where
        R: Ord + Copy,
        S: std::fmt::Debug,
    {
        refusals.sort_by_key(|refusal| (refusal.reason, format!("{:?}", refusal.subject)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(
        Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
    )]
    enum Reason {
        Unpriced,
        Unread,
    }

    #[test]
    fn display_line_includes_the_detail() {
        let refusal: Refusal<Reason, String> =
            Refusal::new(Reason::Unpriced, None, "no price for X");
        assert_eq!(refusal.display_line(), "Unpriced: no price for X");
    }

    #[test]
    fn sort_for_seal_orders_by_reason_then_subject() {
        let mut refusals = vec![
            Refusal::new(Reason::Unread, Some("b".to_string()), "x"),
            Refusal::new(Reason::Unpriced, Some("z".to_string()), "x"),
            Refusal::new(Reason::Unread, Some("a".to_string()), "x"),
        ];
        Refusal::sort_for_seal(&mut refusals);
        let order: Vec<_> = refusals
            .iter()
            .map(|refusal| (refusal.reason, refusal.subject.clone().unwrap_or_default()))
            .collect();
        assert_eq!(
            order,
            vec![
                (Reason::Unpriced, "z".into()),
                (Reason::Unread, "a".into()),
                (Reason::Unread, "b".into()),
            ]
        );
    }

    #[test]
    fn round_trips_through_json() {
        let refusal: Refusal<Reason, String> =
            Refusal::new(Reason::Unread, Some("0xdead".into()), "d");
        let bytes = serde_json::to_vec(&refusal).expect("serialize");
        let back: Refusal<Reason, String> = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(refusal, back);
    }
}
