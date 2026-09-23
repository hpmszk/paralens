//! Equity, leverage, and independent capital.

use rust_decimal::Decimal;

use crate::trust::{Bound, Derived, Lineage};

/// What a state read actually covers.
///
/// Aave's `getUserAccountData` aggregates **every** reserve the address holds,
/// not just the campaign's. That number is a property of the address, not of
/// the campaign position, and it is not additive with a venue-scoped Morpho
/// reading. Carrying the scope in the type stops the two being summed, and the
/// renderer is required to print it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AccountScope {
    /// Scoped to the campaign's venue.
    CampaignVenue,
    /// Every position the address holds in this protocol.
    WholeAccount,
}

/// What unit an [`AccountState`]'s figures are quoted in.
///
/// Aave aggregates into USD itself; Morpho has no USD anywhere in the path —
/// its oracle quotes collateral against the market's **loan token**. Those
/// numbers are not additive and not directly comparable, and a reader that
/// silently called both "USD" would make them look like they were.
///
/// It costs nothing downstream: the efficiency metric consumes only the
/// dimensionless [`AccountState::equity_ratio`], and the USD in
/// [`independent_capital`] comes from Merkl's TVL. Units would leak only
/// through a rendered `gross` / `debt`, which is what this field prevents.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Denomination {
    /// USD, as the protocol's own base currency reports it.
    #[default]
    Usd,
    /// The market's loan token.
    LoanToken { address: String, decimals: u8 },
}

impl Denomination {
    /// A short label for a rendered row.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Denomination::Usd => "USD".to_string(),
            Denomination::LoanToken { address, .. } => {
                format!(
                    "loan token {}…{}",
                    &address[..6],
                    &address[address.len() - 4..]
                )
            }
        }
    }

    /// Whether two readings may be added or compared as magnitudes.
    ///
    /// Two loan-token readings are only commensurable when it is the *same*
    /// loan token; USD readings always are.
    #[must_use]
    pub fn commensurable_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Denomination::Usd, Denomination::Usd) => true,
            (
                Denomination::LoanToken { address: a, .. },
                Denomination::LoanToken { address: b, .. },
            ) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }
}

/// One address's collateral and debt at one block.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AccountState {
    pub address: String,
    pub chain_id: u64,
    pub block: u64,
    pub scope: AccountScope,
    /// Total collateral, USD.
    pub gross: Decimal,
    /// Total debt, USD.
    pub debt: Decimal,
    /// What `gross` and `debt` are quoted in. Defaults to USD so existing
    /// serialized states round-trip unchanged.
    #[serde(default)]
    pub denomination: Denomination,
    /// The protocol's own health factor, when the reader exposes one.
    ///
    /// `None` means not reported, never "healthy": a venue-scoped reader or a
    /// protocol without the concept must not be read as a safe position. An
    /// address with no debt reports an effectively infinite factor on chain,
    /// which is stored as `None` for the same reason — see
    /// [`HEALTH_FACTOR_NO_DEBT_SENTINEL`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_factor: Option<Decimal>,
}

/// Aave returns `type(uint256).max` as the health factor of an address with no
/// debt. Treated as "no factor" rather than as an enormous number, because
/// carrying it into a distribution would make an unlevered address look like
/// the safest levered one.
pub const HEALTH_FACTOR_NO_DEBT_SENTINEL: &str =
    "115792089237316195423570985008687907853269984665640564039457584007913129639935";

impl AccountState {
    #[must_use]
    pub fn equity(&self) -> Decimal {
        self.gross - self.debt
    }

    /// `gross / equity`. `None` when equity is not positive, which is a
    /// refusal rather than an infinity.
    #[must_use]
    pub fn leverage(&self) -> Option<Decimal> {
        let equity = self.equity();
        if equity <= Decimal::ZERO {
            return None;
        }
        self.gross.checked_div(equity)
    }

    /// The fraction of this position funded by the address's own capital.
    ///
    /// `1` when unlevered, approaching `0` as leverage rises. `None` when gross
    /// is zero (nothing to attribute) or equity is not positive.
    #[must_use]
    pub fn equity_ratio(&self) -> Option<Decimal> {
        let equity = self.equity();
        if equity <= Decimal::ZERO || self.gross <= Decimal::ZERO {
            return None;
        }
        equity.checked_div(self.gross)
    }

    /// Whether this position sits within `threshold` of liquidation.
    ///
    /// `false` when no health factor was reported — an unknown factor is not
    /// evidence of safety, and a caller that needs to distinguish "safe" from
    /// "unmeasured" must read [`Self::health_factor`] itself.
    #[must_use]
    pub fn at_risk_below(&self, threshold: Decimal) -> bool {
        self.health_factor.is_some_and(|factor| factor < threshold)
    }

    #[must_use]
    pub fn lineage(&self) -> Lineage {
        Lineage::chain_state(self.chain_id, self.block)
    }
}

/// Independent capital behind a campaign position.
///
/// Derived gross is campaign-scoped (a share of the pool), while equity is
/// account-wide, so subtracting one from the other would be comparing different
/// quantities — an address with large unrelated holdings would show "equity"
/// exceeding its campaign position. Instead the address's observed *equity
/// ratio* is attributed to its campaign position:
///
/// ```text
///   independent_capital = campaign_gross x (equity / account_gross)
/// ```
///
/// This is bounded above by `campaign_gross` by construction, degrades to
/// identity for an unlevered address, and remains an **upper** bound because
/// that equity may itself be borrowed somewhere this read cannot see.
///
/// `sampling` is the bound contributed by how the equity ratio was measured:
/// sparse point-in-time reads have two-sided error, so derive mode passes
/// [`Bound::Unknown`] rather than claiming a direction it has not earned.
#[must_use]
pub fn independent_capital(
    campaign_gross: Derived<Decimal>,
    equity_ratio: Derived<Decimal>,
    sampling: Bound,
) -> Derived<Decimal> {
    campaign_gross
        .zip(equity_ratio, Bound::combine, |gross, ratio| gross * ratio)
        // The structural caveat: equity observed here may be borrowed
        // elsewhere, so the true independent capital can only be lower.
        .map(Bound::Upper, |value| value)
        .map(sampling, |value| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(gross: i64, debt: i64) -> AccountState {
        AccountState {
            address: "0xabc".into(),
            chain_id: 1,
            block: 100,
            scope: AccountScope::WholeAccount,
            gross: Decimal::from(gross),
            debt: Decimal::from(debt),
            health_factor: None,
            denomination: Denomination::Usd,
        }
    }

    #[test]
    fn leverage_matches_the_measured_flagship_position() {
        // Top recipient of the Aave/USDe campaign: $165.5M collateral against
        // $150.2M debt is ~10.8x.
        let position = AccountState {
            gross: Decimal::from_str_exact("165500030").expect("d"),
            debt: Decimal::from_str_exact("150203741").expect("d"),
            ..state(0, 0)
        };
        let leverage = position.leverage().expect("leverage");
        assert!(
            leverage > Decimal::from(10) && leverage < Decimal::from(11),
            "{leverage}"
        );
    }

    #[test]
    fn an_unlevered_account_has_ratio_one_and_leverage_one() {
        let position = state(100, 0);
        assert_eq!(position.equity_ratio(), Some(Decimal::ONE));
        assert_eq!(position.leverage(), Some(Decimal::ONE));
    }

    #[test]
    fn non_positive_equity_refuses_rather_than_returning_infinity() {
        assert_eq!(state(100, 100).leverage(), None);
        assert_eq!(state(100, 150).leverage(), None);
        assert_eq!(state(100, 100).equity_ratio(), None);
        assert_eq!(state(0, 0).equity_ratio(), None);
    }

    #[test]
    fn independent_capital_never_exceeds_campaign_gross() {
        // I4's guarantee, and the reason for the ratio formulation.
        let gross = Derived::exact(Decimal::from(1_000), Lineage::constant());
        let ratio = Derived::exact(
            state(200, 180).equity_ratio().expect("ratio"),
            Lineage::chain_state(1, 100),
        );
        let capital = independent_capital(gross, ratio, Bound::Unknown);
        assert!(*capital.value() <= Decimal::from(1_000));
        assert_eq!(*capital.value(), Decimal::from(100));
    }

    #[test]
    fn unlevered_independent_capital_equals_gross() {
        let gross = Derived::exact(Decimal::from(1_000), Lineage::constant());
        let ratio = Derived::exact(Decimal::ONE, Lineage::chain_state(1, 100));
        let capital = independent_capital(gross, ratio, Bound::Exact);
        assert_eq!(*capital.value(), Decimal::from(1_000));
    }

    #[test]
    fn sparse_sampling_makes_the_bound_unknown_not_upper() {
        // R6: point-in-time reads miss intra-window unwinds in both directions,
        // so no directional claim is warranted.
        let gross = Derived::exact(Decimal::from(1_000), Lineage::constant());
        let ratio = Derived::exact(Decimal::new(5, 1), Lineage::chain_state(1, 100));
        let capital = independent_capital(gross, ratio, Bound::Unknown);
        assert_eq!(capital.bound(), Bound::Unknown);
    }

    #[test]
    fn lineage_records_both_the_share_and_the_chain_read() {
        let gross = Derived::exact(Decimal::from(1_000), Lineage::constant());
        let ratio = Derived::exact(Decimal::ONE, Lineage::chain_state(1, 100));
        let capital = independent_capital(gross, ratio, Bound::Exact);
        assert_eq!(capital.lineage().sources().count(), 2);
    }
}
