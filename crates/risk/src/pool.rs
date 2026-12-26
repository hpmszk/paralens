//! The liquidation price of one position in a pool of collateral.
//!
//! A pool is whatever collateral stands behind a position: an isolated
//! position's own margin, or everything a cross-margined account holds. The
//! pool is liquidatable once its equity falls below the maintenance margin of
//! the positions it backs.

use rust_decimal::Decimal;

use crate::margin::MarginTable;

/// A perpetual position. `size` is signed: positive long, negative short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub size: Decimal,
    pub mark: Decimal,
    pub table: MarginTable,
}

impl Position {
    /// Signed value: what the position adds to equity on top of cash.
    #[must_use]
    pub fn signed_notional(&self) -> Decimal {
        self.size * self.mark
    }

    #[must_use]
    pub fn maintenance(&self) -> Decimal {
        self.table.maintenance(self.signed_notional().abs())
    }
}

/// The mark price of `position` at which its pool becomes liquidatable, with
/// every other price held still.
///
/// `available` is the pool's equity minus the maintenance margin of *all* the
/// positions it backs, this one included. When it is already negative the
/// result is a price the mark has passed.
///
/// `None` when no positive price liquidates the pool through this position
/// alone: for example a long that is small next to the pool's equity.
///
/// The tier that applies is the one the position is in *at the liquidation
/// price*, not the one it is in now. A short that grows as the price rises can
/// cross into a stricter tier on the way.
#[must_use]
pub fn liquidation_price(position: &Position, available: Decimal) -> Option<Decimal> {
    let quantity = position.size.abs();
    if quantity.is_zero() {
        return None;
    }
    // Pool equity less every *other* position's maintenance, as a function of
    // this position's price p, is `fixed + size * p`. Liquidation is where that
    // equals this position's own maintenance, `quantity * p * rate - deduction`.
    let fixed = available + position.maintenance() - position.signed_notional();
    position.table.brackets().iter().find_map(|bracket| {
        let slope = position.size - quantity * bracket.rate;
        if slope.is_zero() {
            return None;
        }
        let price = -(fixed + bracket.deduction).checked_div(slope)?;
        let notional = quantity.checked_mul(price)?;
        let in_bracket =
            notional >= bracket.lower && bracket.upper.is_none_or(|upper| notional < upper);
        (price > Decimal::ZERO && in_bracket).then_some(price)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::margin::Tier;

    fn dec(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn position(size: &str, mark: &str, table: MarginTable) -> Position {
        Position {
            size: dec(size),
            mark: dec(mark),
            table,
        }
    }

    fn tiered() -> MarginTable {
        MarginTable::new(&[
            Tier {
                lower_bound: Decimal::ZERO,
                max_leverage: 10,
            },
            Tier {
                lower_bound: dec("3000000"),
                max_leverage: 5,
            },
        ])
        .unwrap()
    }

    /// At the returned price, equity must equal maintenance. This is the
    /// definition, checked without reusing the solver's algebra.
    fn assert_is_liquidation_point(position: &Position, available: Decimal, price: Decimal) {
        let equity = available + position.maintenance();
        let moved = Position {
            mark: price,
            ..position.clone()
        };
        let equity_then = equity + position.size * (price - position.mark);
        assert!(
            (equity_then - moved.maintenance()).abs() < dec("0.000001"),
            "equity {equity_then} vs maintenance {}",
            moved.maintenance()
        );
    }

    #[test]
    fn long_and_short_liquidate_on_opposite_sides() {
        for size in ["1", "-1"] {
            let position = position(size, "100", MarginTable::flat(10).unwrap());
            let available = dec("10") - position.maintenance();
            let price = liquidation_price(&position, available).unwrap();
            assert_eq!(price < dec("100"), position.size > Decimal::ZERO);
            assert_is_liquidation_point(&position, available, price);
        }
    }

    #[test]
    fn a_short_uses_the_tier_it_grows_into() {
        // 2M of notional now, in the 10x tier; liquidated above 3M, in the 5x tier.
        let position = position("-20000", "100", tiered());
        let available = dec("2000000");
        let price = liquidation_price(&position, available).unwrap();
        assert!(price * dec("20000") > dec("3000000"));
        assert_is_liquidation_point(&position, available, price);
    }

    #[test]
    fn a_long_uses_the_tier_it_shrinks_into() {
        let position = position("40000", "100", tiered());
        let available = dec("1500000");
        let price = liquidation_price(&position, available).unwrap();
        assert!(price * dec("40000") < dec("3000000"));
        assert_is_liquidation_point(&position, available, price);
    }

    #[test]
    fn a_long_backed_by_more_than_its_value_has_no_liquidation_price() {
        let position = position("1", "100", MarginTable::flat(10).unwrap());
        assert_eq!(liquidation_price(&position, dec("500")), None);
    }

    #[test]
    fn an_underwater_pool_gives_a_price_already_passed() {
        let position = position("1", "100", MarginTable::flat(10).unwrap());
        let price = liquidation_price(&position, dec("-1")).unwrap();
        assert!(price > dec("100"));
    }
}
