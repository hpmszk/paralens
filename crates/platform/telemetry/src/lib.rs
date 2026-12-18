//! Prometheus metrics, kept deliberately small: counters and gauges with
//! labels, rendered in the text exposition format (version 0.0.4).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricType {
    Counter,
    Gauge,
}

#[derive(Debug, Default)]
struct Family {
    help: &'static str,
    kind: Option<MetricType>,
    series: BTreeMap<Vec<(String, String)>, f64>,
}

/// A shared metrics registry. Cloning shares the same values.
#[derive(Debug, Clone, Default)]
pub struct Registry {
    inner: Arc<Mutex<BTreeMap<&'static str, Family>>>,
}

fn key(labels: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut k: Vec<(String, String)> = labels
        .iter()
        .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
        .collect();
    k.sort();
    k
}

impl Registry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn update(
        &self,
        name: &'static str,
        help: &'static str,
        kind: MetricType,
        labels: &[(&str, &str)],
        f: impl FnOnce(&mut f64),
    ) {
        let mut map = self.inner.lock().expect("metrics lock");
        let family = map.entry(name).or_default();
        family.help = help;
        family.kind = Some(kind);
        f(family.series.entry(key(labels)).or_insert(0.0));
    }

    /// Add `by` to a counter.
    pub fn inc_by(&self, name: &'static str, help: &'static str, labels: &[(&str, &str)], by: f64) {
        self.update(name, help, MetricType::Counter, labels, |v| *v += by);
    }

    /// Add one to a counter.
    pub fn inc(&self, name: &'static str, help: &'static str, labels: &[(&str, &str)]) {
        self.inc_by(name, help, labels, 1.0);
    }

    /// Set a gauge.
    pub fn set(&self, name: &'static str, help: &'static str, labels: &[(&str, &str)], value: f64) {
        self.update(name, help, MetricType::Gauge, labels, |v| *v = value);
    }

    /// Current value of a series, for tests and health checks.
    #[must_use]
    pub fn get(&self, name: &str, labels: &[(&str, &str)]) -> Option<f64> {
        let map = self.inner.lock().expect("metrics lock");
        map.get(name)?.series.get(&key(labels)).copied()
    }

    /// Render every family in the Prometheus text format.
    #[must_use]
    pub fn render(&self) -> String {
        let map = self.inner.lock().expect("metrics lock");
        let mut out = String::new();
        for (name, family) in map.iter() {
            let kind = match family.kind {
                Some(MetricType::Counter) => "counter",
                _ => "gauge",
            };
            let _ = writeln!(out, "# HELP {name} {}", family.help);
            let _ = writeln!(out, "# TYPE {name} {kind}");
            for (labels, value) in &family.series {
                if labels.is_empty() {
                    let _ = writeln!(out, "{name} {value}");
                } else {
                    let body: Vec<String> = labels
                        .iter()
                        .map(|(k, v)| format!("{k}=\"{}\"", escape(v)))
                        .collect();
                    let _ = writeln!(out, "{name}{{{}}} {value}", body.join(","));
                }
            }
        }
        out
    }
}

fn escape(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// An axum handler body for `/metrics`.
#[must_use]
pub fn response(registry: &Registry) -> axum::response::Response {
    use axum::response::IntoResponse;
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        registry.render(),
    )
        .into_response()
}

/// Serve `/metrics` on `addr` until the process exits.
///
/// # Errors
/// Returns an error when the address cannot be bound.
pub async fn serve(addr: SocketAddr, registry: Registry) -> std::io::Result<()> {
    let app = axum::Router::new().route(
        "/metrics",
        axum::routing::get(move || {
            let r = registry.clone();
            async move { response(&r) }
        }),
    );
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_counters_and_gauges() {
        let r = Registry::new();
        r.inc(
            "paralens_reorgs_total",
            "Reorgs handled.",
            &[("chain", "1")],
        );
        r.inc(
            "paralens_reorgs_total",
            "Reorgs handled.",
            &[("chain", "1")],
        );
        r.set(
            "paralens_tip_lag_blocks",
            "Head minus last held block.",
            &[("chain", "1")],
            3.0,
        );
        let text = r.render();
        assert!(
            text.contains("# TYPE paralens_reorgs_total counter"),
            "{text}"
        );
        assert!(
            text.contains("paralens_reorgs_total{chain=\"1\"} 2"),
            "{text}"
        );
        assert!(
            text.contains("paralens_tip_lag_blocks{chain=\"1\"} 3"),
            "{text}"
        );
        assert_eq!(r.get("paralens_reorgs_total", &[("chain", "1")]), Some(2.0));
    }

    #[test]
    fn escapes_label_values() {
        let r = Registry::new();
        r.set("g", "h", &[("route", "a\"b")], 1.0);
        assert!(r.render().contains("route=\"a\\\"b\""));
    }
}
