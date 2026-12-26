//! Derive an account's margin figures and compare them with Hyperliquid's.

use std::collections::BTreeMap;

use paralens_verify::{Claimed, ContentId, Derived, Refusal};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::hyperliquid::rules::Markets;
use crate::hyperliquid::wire::{AccountCapture, AccountMode, LeverageKind, WirePosition};
use crate::hyperliquid::{state_lineage, HyperliquidRisk};
use crate::pool::{liquidation_price, Position};

/// Relative error up to which two figures count as the same: a tenth of a
/// basis point. Hyperliquid rounds what it reports.
const SAME: f64 = 1e-5;
/// Dollar figures are reported to six decimals, so tiny ones can differ by more
/// than [`SAME`] through rounding alone.
const SAME_USD: f64 = 1e-4;
/// Prices are reported to ten decimals, which is coarse for a price near zero.
const SAME_PRICE: f64 = 1e-10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Figure {
    /// `liquidationPx` of a cross-margined position.
    LiquidationPriceCross,
    /// `liquidationPx` of an isolated position.
    LiquidationPriceIsolated,
    /// `crossMaintenanceMarginUsed` of one exchange.
    CrossMaintenance,
    /// `tokenToAvailableAfterMaintenance` of a unified account.
    AvailableAfterMaintenance,
}

impl Figure {
    /// How far apart two equal figures can be once reported.
    fn rounding(self) -> f64 {
        match self {
            Self::LiquidationPriceCross | Self::LiquidationPriceIsolated => SAME_PRICE,
            Self::CrossMaintenance | Self::AvailableAfterMaintenance => SAME_USD,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agreement {
    /// Within a tenth of a basis point, or the rounding of the reported figure.
    Same,
    /// Both say there is no liquidation price.
    BothNone,
    Within1Bp,
    Within10Bp,
    Within1Pct,
    Worse,
    /// Hyperliquid reports a price; none was derived.
    OnlyVenue,
    /// A price was derived; Hyperliquid reports none.
    OnlyDerived,
}

impl Agreement {
    #[must_use]
    pub fn agrees(self) -> bool {
        matches!(self, Self::Same | Self::BothNone)
    }
}

/// One figure, derived and claimed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub figure: Figure,
    /// Market, exchange or token index, depending on the figure.
    pub of: String,
    pub claimed: Option<f64>,
    pub derived: Option<f64>,
    pub agreement: Agreement,
}

/// Why a figure was not derived. Declaration order is the stored sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    /// Portfolio margin counts spot assets as collateral; not modelled yet.
    PortfolioMargin,
    /// An account mode this crate has not been shown to handle.
    UnknownAccountMode,
    /// No margin schedule for the market.
    UnknownMarket,
    /// The response lacks a field the derivation needs.
    MissingState,
}

/// The result for one account. Empty of both means it holds no positions.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AccountCheck {
    pub comparisons: Vec<Comparison>,
    #[serde(serialize_with = "refusal_lines")]
    pub refusals: Vec<Refusal<RefusalReason, String>>,
}

fn refusal_lines<S: serde::Serializer>(
    refusals: &[Refusal<RefusalReason, String>],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(refusals.iter().map(Refusal::display_line))
}

type Claim = Claimed<Decimal, HyperliquidRisk>;

fn compare(
    figure: Figure,
    of: &str,
    claimed: Option<&Claim>,
    derived: Option<&Derived<Decimal>>,
) -> Comparison {
    let (claimed, derived, agreement) = match (claimed, derived) {
        (Some(claim), Some(derived)) => {
            let divergence = claim.compare(derived);
            let error = divergence.delta.abs();
            let relative = error / divergence.claimed.abs();
            let agreement = if relative <= SAME || error <= figure.rounding() {
                Agreement::Same
            } else if relative <= 1e-4 {
                Agreement::Within1Bp
            } else if relative <= 1e-3 {
                Agreement::Within10Bp
            } else if relative <= 1e-2 {
                Agreement::Within1Pct
            } else {
                Agreement::Worse
            };
            (
                Some(divergence.claimed),
                Some(divergence.derived),
                agreement,
            )
        }
        (Some(claim), None) => {
            let shown = claim.compare(&Derived::exact(
                Decimal::ZERO,
                paralens_verify::Lineage::constant(),
            ));
            (Some(shown.claimed), None, Agreement::OnlyVenue)
        }
        (None, Some(derived)) => {
            use paralens_verify::trust::Metric as _;
            (
                None,
                Some(derived.value().as_f64_for_report()),
                Agreement::OnlyDerived,
            )
        }
        (None, None) => (None, None, Agreement::BothNone),
    };
    Comparison {
        figure,
        of: of.to_owned(),
        claimed,
        derived,
        agreement,
    }
}

/// A position ready for the solver, with the claim kept apart from it.
struct Loaded<'a> {
    wire: &'a WirePosition,
    position: Position,
    token: u32,
}

fn load<'a>(
    wire: &'a WirePosition,
    markets: &Markets,
) -> Result<Loaded<'a>, Refusal<RefusalReason, String>> {
    let refuse = |reason, details: &str| Refusal::new(reason, Some(wire.coin.clone()), details);
    let table = markets
        .for_position(&wire.coin, wire.max_leverage)
        .ok_or_else(|| refuse(RefusalReason::UnknownMarket, "no margin schedule"))?;
    let (_, token) = markets
        .current(&wire.coin)
        .ok_or_else(|| refuse(RefusalReason::UnknownMarket, "no margin schedule"))?;
    let mark = wire
        .position_value
        .checked_div(wire.szi.abs())
        .ok_or_else(|| refuse(RefusalReason::MissingState, "position size is zero"))?;
    Ok(Loaded {
        wire,
        position: Position {
            size: wire.szi,
            mark,
            table,
        },
        token,
    })
}

/// Derive every margin figure for `account` and compare it with the reported
/// one. `snapshot` identifies the capture the account came from.
///
/// If any position in an account cannot be loaded the whole account is
/// refused: cross positions share collateral, so leaving one out would make
/// every other figure wrong.
#[must_use]
pub fn check(account: &AccountCapture, markets: &Markets, snapshot: &ContentId) -> AccountCheck {
    let mut out = AccountCheck::default();
    if account.perp.values().all(|s| s.asset_positions.is_empty()) {
        return out;
    }
    let mode_refusal = match account.mode {
        AccountMode::Default | AccountMode::UnifiedAccount => None,
        AccountMode::PortfolioMargin => Some(RefusalReason::PortfolioMargin),
        AccountMode::Unknown => Some(RefusalReason::UnknownAccountMode),
    };
    if let Some(reason) = mode_refusal {
        out.refusals
            .push(Refusal::new(reason, None, "account skipped"));
        return out;
    }

    let mut loaded: BTreeMap<&str, Vec<Loaded<'_>>> = BTreeMap::new();
    for (exchange, state) in &account.perp {
        let positions: Result<Vec<_>, _> = state
            .asset_positions
            .iter()
            .map(|asset| load(&asset.position, markets))
            .collect();
        match positions {
            Ok(positions) => {
                loaded.insert(exchange, positions);
            }
            Err(refusal) => {
                out.refusals.push(refusal);
                return out;
            }
        }
    }

    let derived = |value| Derived::exact(value, state_lineage(snapshot.clone()));
    let claim = |value| Claim::new(value, snapshot.clone());
    let is_cross = |p: &&Loaded<'_>| p.wire.leverage.kind == LeverageKind::Cross;

    // Maintenance per exchange, and what each cross pool has left after it.
    let mut maintenance: BTreeMap<&str, Decimal> = BTreeMap::new();
    for (exchange, state) in &account.perp {
        let total: Decimal = loaded[exchange.as_str()]
            .iter()
            .filter(is_cross)
            .map(|p| p.position.maintenance())
            .sum();
        maintenance.insert(exchange, total);
        out.comparisons.push(compare(
            Figure::CrossMaintenance,
            exchange,
            Some(&claim(state.cross_maintenance_margin_used)),
            Some(&derived(total)),
        ));
    }

    // Isolated positions stand alone in every account mode.
    let mut isolated_equity: BTreeMap<u32, Decimal> = BTreeMap::new();
    for p in loaded.values().flatten().filter(|p| !is_cross(p)) {
        let Some(cash) = p.wire.leverage.raw_usd else {
            out.refusals.push(Refusal::new(
                RefusalReason::MissingState,
                Some(p.wire.coin.clone()),
                "isolated position without rawUsd",
            ));
            return out;
        };
        let equity = cash + p.position.signed_notional();
        *isolated_equity.entry(p.token).or_default() += equity;
        let price = liquidation_price(&p.position, equity - p.position.maintenance());
        out.comparisons.push(compare(
            Figure::LiquidationPriceIsolated,
            &p.wire.coin,
            p.wire.liquidation_px.map(claim).as_ref(),
            price.map(derived).as_ref(),
        ));
    }

    // What backs the cross positions: each exchange's own balance, or for a
    // unified account the whole balance of the collateral token.
    let unified: Option<BTreeMap<u32, Decimal>> = (account.mode == AccountMode::UnifiedAccount)
        .then(|| {
            let mut available: BTreeMap<u32, Decimal> = BTreeMap::new();
            for balance in &account.spot.balances {
                if let Some(token) = balance.token {
                    *available.entry(token).or_default() += balance.total;
                }
            }
            for (token, equity) in &isolated_equity {
                *available.entry(*token).or_default() -= *equity;
            }
            for p in loaded.values().flatten().filter(is_cross) {
                *available.entry(p.token).or_default() -= p.position.maintenance();
            }
            available
        });
    if let Some(available) = &unified {
        for (token, claimed) in account
            .spot
            .token_to_available_after_maintenance
            .iter()
            .flatten()
        {
            let value = available.get(token).copied().unwrap_or_default();
            // Hyperliquid floors this one at zero.
            out.comparisons.push(compare(
                Figure::AvailableAfterMaintenance,
                &token.to_string(),
                Some(&claim(*claimed)),
                Some(&derived(value.max(Decimal::ZERO))),
            ));
        }
    }

    for (exchange, state) in &account.perp {
        let positions = &loaded[exchange.as_str()];
        let signed: Decimal = positions
            .iter()
            .filter(is_cross)
            .map(|p| p.position.signed_notional())
            .sum();
        let own =
            state.cross_margin_summary.total_raw_usd + signed - maintenance[exchange.as_str()];
        for p in positions.iter().filter(is_cross) {
            let available = match &unified {
                Some(pools) => pools.get(&p.token).copied().unwrap_or_default(),
                None => own,
            };
            let price = liquidation_price(&p.position, available);
            out.comparisons.push(compare(
                Figure::LiquidationPriceCross,
                &p.wire.coin,
                p.wire.liquidation_px.map(claim).as_ref(),
                price.map(derived).as_ref(),
            ));
        }
    }
    out
}

/// Counts over many accounts, by account mode and figure.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub accounts_with_positions: usize,
    pub accounts_compared: usize,
    /// Compared accounts in which every figure agrees.
    pub accounts_fully_agreeing: usize,
    pub refused: BTreeMap<RefusalReason, usize>,
    pub figures: BTreeMap<Figure, BTreeMap<Agreement, usize>>,
}

impl Summary {
    pub fn add(&mut self, check: &AccountCheck) {
        if check.comparisons.is_empty() && check.refusals.is_empty() {
            return;
        }
        self.accounts_with_positions += 1;
        for refusal in &check.refusals {
            *self.refused.entry(refusal.reason).or_default() += 1;
        }
        if !check.refusals.is_empty() {
            return;
        }
        self.accounts_compared += 1;
        if check.comparisons.iter().all(|c| c.agreement.agrees()) {
            self.accounts_fully_agreeing += 1;
        }
        for comparison in &check.comparisons {
            *self
                .figures
                .entry(comparison.figure)
                .or_default()
                .entry(comparison.agreement)
                .or_default() += 1;
        }
    }
}
