//! Time-weighted averages over step functions.

use rust_decimal::Decimal;

use crate::campaign::window::AnalysisWindow;

/// An observation that holds from `timestamp` until the next observation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StepPoint {
    pub timestamp: i64,
    pub value: Decimal,
}

impl StepPoint {
    #[must_use]
    pub fn new(timestamp: i64, value: Decimal) -> Self {
        Self { timestamp, value }
    }
}

/// Time-weighted average of a step function over `window`.
///
/// Each point's value holds until the next point's timestamp, and the final
/// point holds to the window's end. Points outside the window contribute only
/// the part of their segment that overlaps it, so an observation predating the
/// campaign still carries its value into the opening seconds.
///
/// Returns `None` when there is nothing to average — no points, an empty
/// window, or no overlap — rather than a zero that would read as a measurement.
#[must_use]
pub fn time_weighted_average(points: &[StepPoint], window: &AnalysisWindow) -> Option<Decimal> {
    if points.is_empty() || window.is_empty() {
        return None;
    }

    // Sort defensively: callers assemble points from paginated API responses,
    // and a time integral over out-of-order steps is silently wrong rather than
    // loudly broken.
    let mut ordered: Vec<&StepPoint> = points.iter().collect();
    ordered.sort_by_key(|point| point.timestamp);

    let mut weighted_total = Decimal::ZERO;
    let mut total_weight: i64 = 0;

    for (index, point) in ordered.iter().enumerate() {
        let segment_end = ordered
            .get(index + 1)
            .map_or(window.end, |next| next.timestamp);
        let seconds = window.overlap_seconds(point.timestamp, segment_end);
        if seconds == 0 {
            continue;
        }
        let weight = Decimal::from(seconds);
        let contribution = point.value.checked_mul(weight)?;
        weighted_total = weighted_total.checked_add(contribution)?;
        total_weight = total_weight.checked_add(seconds)?;
    }

    if total_weight == 0 {
        return None;
    }
    weighted_total.checked_div(Decimal::from(total_weight))
}

/// The smallest and largest values observed inside `window`.
///
/// Reported alongside a sparse average so the reader can see the spread the
/// mean is hiding — the honest response to sampling error whose direction is
/// unknown.
#[must_use]
pub fn envelope(points: &[StepPoint], window: &AnalysisWindow) -> Option<(Decimal, Decimal)> {
    let mut seen = points
        .iter()
        .filter(|point| point.timestamp >= window.start && point.timestamp <= window.end)
        .map(|point| point.value);
    let first = seen.next()?;
    Some(seen.fold((first, first), |(low, high), value| {
        (low.min(value), high.max(value))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::window::AnalysisWindow;

    fn window(start: i64, end: i64) -> AnalysisWindow {
        AnalysisWindow::clamp(start, end, Some(end))
    }

    fn dec(value: i64) -> Decimal {
        Decimal::from(value)
    }

    #[test]
    fn a_constant_series_averages_to_its_value() {
        let points = vec![StepPoint::new(0, dec(100))];
        assert_eq!(
            time_weighted_average(&points, &window(0, 1_000)),
            Some(dec(100))
        );
    }

    #[test]
    fn weights_are_durations_not_sample_counts() {
        // 100 for 900s, then 200 for 100s -> 110, not the 150 a naive mean
        // over two samples would give.
        let points = vec![StepPoint::new(0, dec(100)), StepPoint::new(900, dec(200))];
        assert_eq!(
            time_weighted_average(&points, &window(0, 1_000)),
            Some(dec(110))
        );
    }

    #[test]
    fn is_order_independent() {
        let ascending = vec![StepPoint::new(0, dec(100)), StepPoint::new(900, dec(200))];
        let descending = vec![StepPoint::new(900, dec(200)), StepPoint::new(0, dec(100))];
        assert_eq!(
            time_weighted_average(&ascending, &window(0, 1_000)),
            time_weighted_average(&descending, &window(0, 1_000))
        );
    }

    #[test]
    fn a_point_before_the_window_carries_into_it() {
        let points = vec![StepPoint::new(-500, dec(50)), StepPoint::new(500, dec(150))];
        // 50 for [0,500), 150 for [500,1000) -> 100
        assert_eq!(
            time_weighted_average(&points, &window(0, 1_000)),
            Some(dec(100))
        );
    }

    #[test]
    fn points_entirely_after_the_window_contribute_nothing() {
        let points = vec![StepPoint::new(0, dec(100)), StepPoint::new(5_000, dec(999))];
        assert_eq!(
            time_weighted_average(&points, &window(0, 1_000)),
            Some(dec(100))
        );
    }

    #[test]
    fn nothing_to_average_returns_none_not_zero() {
        assert_eq!(time_weighted_average(&[], &window(0, 1_000)), None);
        let points = vec![StepPoint::new(0, dec(100))];
        assert_eq!(time_weighted_average(&points, &window(5, 5)), None);
    }

    #[test]
    fn exactness_survives_values_an_f64_would_round() {
        let precise = Decimal::from_str_exact("62000103.022455471234").expect("decimal");
        let points = vec![StepPoint::new(0, precise)];
        assert_eq!(
            time_weighted_average(&points, &window(0, 1_000)),
            Some(precise)
        );
    }

    #[test]
    fn envelope_reports_the_spread_the_mean_hides() {
        let points = vec![
            StepPoint::new(0, dec(100)),
            StepPoint::new(400, dec(10)),
            StepPoint::new(800, dec(190)),
        ];
        assert_eq!(
            envelope(&points, &window(0, 1_000)),
            Some((dec(10), dec(190)))
        );
    }
}
