//! `ProtocolIntelReport` v2 — the delivered protocol-intelligence artifact.
//!
//! Section order mirrors what a risk buyer pays for: **markets** (per-market
//! behavior), **liquidations** (forensics), **risk** (concentration / velocity /
//! reverts), then users and — demoted to context — usage. Every aggregate
//! carries provenance in `data_quality`; no number ships without its caveats.

use paralens::morpho::MarketRegistry;
use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::enrich::{build_users, UsersSection};
use crate::liquidations::{build_liquidations, LiquidationForensics};
use crate::markets::{build_markets, MarketRollup};
use crate::smart_money::{build_smart_money, SmartMoneyEntry};
use crate::usage::{build_usage, ProtocolUsage};
use crate::vaults::{build_vaults, VaultRollup};
use crate::ProtocolDefinition;

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolMeta {
    pub id: String,
    pub name: String,
    pub chain_id: u64,
    pub contract_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RiskSummary {
    /// Reverted share of all observed txs (0–1).
    pub revert_rate: f64,
    /// Highest in-window withdrawal-velocity ratio across markets (`last day /
    /// trailing mean`); a baseline-relative z-score lands with the deviation
    /// product.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_withdraw_velocity_ratio: Option<f64>,
    /// Markets that are cooling with a concentrated exit (top-3 withdrawers own
    /// ≥50% of exit flow) — the "one whale can move this market" list.
    pub exit_pressure_markets: Vec<String>,
    /// ≥3 failed liquidation attempts in the window.
    pub failed_liquidation_cluster: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataQuality {
    /// Share of txs that carried a USD valuation.
    pub priced_tx_pct: f64,
    /// Share of Morpho actions that received a USD attribution.
    pub usd_attributed_action_pct: f64,
    /// Markets whose id could not be resolved to (loan, collateral, LLTV).
    pub unresolved_markets: usize,
    /// Wallets whose balances were reconciliation-verified (Phase C wires this).
    pub reconciled_wallets: usize,
    pub caveats: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolIntelReport {
    pub protocol: ProtocolMeta,
    /// How many of the input transactions were attributed to this protocol.
    pub observed_txs: usize,
    // ── the wedge ──
    pub markets: Vec<MarketRollup>,
    /// MetaMorpho vault rollups (allocator rotation) — empty until vault labels
    /// are supplied and the feed carries vault-attributed actions.
    pub vaults: Vec<VaultRollup>,
    pub liquidations: LiquidationForensics,
    pub risk: RiskSummary,
    // ── users ──
    pub users: UsersSection,
    /// Legacy net-usd ranking, kept for compatibility; `users` is the real view.
    pub smart_money: Vec<SmartMoneyEntry>,
    /// Baseline-relative deviations (empty when no baseline store was supplied;
    /// filled via `crate::baseline::detect_and_update`).
    pub deviations: Vec<crate::baseline::Deviation>,
    /// Decision-language headlines derived from the sections above (filled via
    /// `crate::findings::build_findings` after deviations land, so baseline
    /// breaks can feed the strip).
    pub findings: Vec<crate::findings::Finding>,
    // ── context (demoted) ──
    pub usage: ProtocolUsage,
    pub data_quality: DataQuality,
}

impl ProtocolIntelReport {
    /// Build the v2 report. `market_registry` (when available) resolves market
    /// ids to human labels via `symbol_of`; both may be absent — labels then
    /// show as unresolved rather than pretending.
    #[must_use]
    pub fn build_v2(
        def: &ProtocolDefinition,
        all_txs: &[ProtocolTx],
        top_wallets: usize,
        market_registry: Option<&MarketRegistry>,
        symbol_of: &dyn Fn(alloy_primitives::Address) -> Option<String>,
        vault_labels: &std::collections::BTreeMap<String, String>,
    ) -> Self {
        let scoped: Vec<ProtocolTx> =
            all_txs.iter().filter(|t| t.touches(def)).cloned().collect();

        let label_of = |id: &str| -> Option<String> {
            let reg = market_registry?;
            let parsed: alloy_primitives::B256 = id.parse().ok()?;
            match reg.label(&parsed, symbol_of) {
                (label, paralens::morpho::LabelConfidence::Resolved) => Some(label),
                _ => None,
            }
        };

        let usage = build_usage(&scoped);
        let known_vaults: std::collections::BTreeSet<String> =
            vault_labels.keys().cloned().collect();
        let markets = build_markets(&scoped, &label_of, &known_vaults);
        let liquidations = build_liquidations(&scoped);
        let smart_money = build_smart_money(&scoped, def, top_wallets);
        let users = build_users(&scoped, def, top_wallets);
        let vaults = build_vaults(&scoped, vault_labels);

        let total_actions: usize = scoped.iter().map(|t| t.morpho_actions.len()).sum();
        let priced_actions: usize = markets
            .iter()
            .map(|m| (m.usd_attributed_pct / 100.0 * m.actions_total as f64).round() as usize)
            .sum();
        let unresolved_markets = markets
            .iter()
            .filter(|m| m.label_confidence == "unresolved")
            .count();

        let mut caveats = Vec::new();
        if total_actions == 0 && !scoped.is_empty() {
            caveats.push(
                "feed carries no Morpho action columns (pre-schema-91 fetch); market and \
                 liquidation views are empty — re-fetch to populate"
                    .to_string(),
            );
        }
        if unresolved_markets > 0 {
            caveats.push(format!(
                "{unresolved_markets} market id(s) unresolved — provide market_registry.json \
                 (CreateMarket scan or on-chain dump) for human labels"
            ));
        }
        if !vault_labels.is_empty() && vaults.is_empty() && total_actions > 0 {
            caveats.push(
                "no vault-attributed actions in this window — vault reallocations \
                 route via the vault contract (tx.to = vault), so the log-capture \
                 fetch (protocol_activity_query) is required to see them"
                    .to_string(),
            );
        }
        if usage.priced_tx_pct < 100.0 {
            caveats.push(format!(
                "{:.1}% of txs carry USD valuations; unpriced txs contribute counts, not dollars",
                usage.priced_tx_pct
            ));
        }

        let exit_pressure_markets = markets
            .iter()
            .filter(|m| m.trend == "cooling" && m.concentration.top3_withdraw_pct >= 50.0)
            .map(|m| m.market_id.clone())
            .collect();
        // Ignore ratios built on effectively-zero trailing means: a $3/day
        // market jumping once prints a millions-× ratio that is noise, not
        // signal. Findings apply a stricter USD materiality bar on top.
        let top_withdraw_velocity_ratio = markets
            .iter()
            .filter_map(|m| m.withdrawal_velocity.as_ref())
            .filter(|v| {
                if v.unit.eq_ignore_ascii_case("usd") {
                    v.trailing_mean >= 100.0
                } else {
                    v.trailing_mean >= 5.0
                }
            })
            .map(|v| v.ratio)
            .fold(None::<f64>, |acc, r| Some(acc.map_or(r, |a| a.max(r))));

        let risk = RiskSummary {
            revert_rate: if scoped.is_empty() {
                0.0
            } else {
                scoped.iter().filter(|t| t.reverted).count() as f64 / scoped.len() as f64
            },
            top_withdraw_velocity_ratio,
            exit_pressure_markets,
            failed_liquidation_cluster: liquidations.failed_cluster,
        };

        let data_quality = DataQuality {
            priced_tx_pct: usage.priced_tx_pct,
            usd_attributed_action_pct: if total_actions == 0 {
                0.0
            } else {
                100.0 * priced_actions as f64 / total_actions as f64
            },
            unresolved_markets,
            reconciled_wallets: users
                .top_wallets
                .iter()
                .filter(|u| u.reconcile_status == "verified")
                .count(),
            caveats,
        };

        Self {
            protocol: ProtocolMeta {
                id: def.id.as_str().to_string(),
                name: def.name.clone(),
                chain_id: def.chain_id,
                contract_count: def.contracts.len(),
            },
            observed_txs: scoped.len(),
            markets,
            vaults,
            liquidations,
            risk,
            users,
            smart_money,
            deviations: Vec::new(),
            findings: Vec::new(),
            usage,
            data_quality,
        }
    }

    /// v1 entry point, kept for compatibility: no market registry, no symbols.
    #[must_use]
    pub fn build(def: &ProtocolDefinition, all_txs: &[ProtocolTx], top_wallets: usize) -> Self {
        Self::build_v2(def, all_txs, top_wallets, None, &|_| None, &Default::default())
    }

    /// Pretty JSON for `protocol_intel.json`.
    pub fn to_json(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}
