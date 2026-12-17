//! What each paid operation costs. One table feeds the x402 middleware,
//! `/v1/pricing`, `/v1/capabilities`, the OpenAPI document and the MCP tool
//! list, so the advertised price and the charged price cannot drift.

use axum::http::Method;
use serde::Serialize;

/// USDC has 6 decimals on every network ParaLens accepts.
pub const USDC_DECIMALS: u32 = 6;

/// A paid operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Product {
    /// Stable id, also the MCP tool name where one exists.
    pub id: &'static str,
    #[serde(serialize_with = "ser_method")]
    pub method: Method,
    /// Axum route template.
    pub route: &'static str,
    /// Bazaar-style template (`:param`).
    pub route_template: &'static str,
    /// Price per unit in USDC atomic units (1 = 0.000001 USDC).
    pub unit_price_atomic: u64,
    /// What one unit is.
    pub unit: &'static str,
    /// Most units in one request.
    pub max_units: u32,
    /// Seconds the signed authorization must stay valid; covers the work.
    pub max_timeout_seconds: u64,
    pub description: &'static str,
}

fn ser_method<S: serde::Serializer>(m: &Method, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(m.as_str())
}

pub const EXPLAIN_CONTRACT: Product = Product {
    id: "explain_contract",
    method: Method::GET,
    route: "/v1/contracts/{chain}/{address}",
    route_template: "/v1/contracts/:chain/:address",
    unit_price_atomic: 10_000,
    unit: "request",
    max_units: 1,
    max_timeout_seconds: 60,
    description: "What a contract is and can do, from its bytecode at the finalized block, with evidence for each finding. Works for unverified contracts.",
};

pub const ANALYZE_TRANSACTION: Product = Product {
    id: "analyze_transaction",
    method: Method::GET,
    route: "/v1/transactions/{chain}/{hash}",
    route_template: "/v1/transactions/:chain/:hash",
    unit_price_atomic: 20_000,
    unit: "request",
    max_units: 1,
    max_timeout_seconds: 180,
    description: "What a transaction did: value movements, step-by-step execution, intent classification with confidence, protocols touched and transaction-local economics, from its full call trace.",
};

pub const EXPLAIN_CONTRACTS_BATCH: Product = Product {
    id: "explain_contracts_batch",
    method: Method::POST,
    route: "/v1/contracts/batch",
    route_template: "/v1/contracts/batch",
    unit_price_atomic: 8_000,
    unit: "address",
    max_units: 25,
    max_timeout_seconds: 120,
    description: "explain_contract for up to 25 addresses on one chain, priced per address.",
};

pub const PRODUCTS: [Product; 3] = [
    EXPLAIN_CONTRACT,
    ANALYZE_TRANSACTION,
    EXPLAIN_CONTRACTS_BATCH,
];

/// The product served at an axum matched path.
#[must_use]
pub fn product_for(route: &str, method: &Method) -> Option<&'static Product> {
    PRODUCTS
        .iter()
        .find(|p| p.route == route && p.method == *method)
}

/// `10000` → `"0.01"`.
#[must_use]
pub fn usd(atomic: u64) -> String {
    let scale = 10u64.pow(USDC_DECIMALS);
    let whole = atomic / scale;
    let frac = format!("{:06}", atomic % scale);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{whole}")
    } else {
        format!("{whole}.{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_render_as_dollars() {
        assert_eq!(usd(10_000), "0.01");
        assert_eq!(usd(20_000), "0.02");
        assert_eq!(usd(8_000), "0.008");
        assert_eq!(usd(1_000_000), "1");
        assert_eq!(usd(1_500_000), "1.5");
    }

    #[test]
    fn every_product_is_found_by_its_route() {
        for p in &PRODUCTS {
            assert_eq!(product_for(p.route, &p.method), Some(p));
        }
        assert!(product_for("/v1/feed/{chain}/{date}", &Method::GET).is_none());
    }
}
