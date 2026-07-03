//! Feature: MetaMorpho / Curator Intelligence — per-vault flows and allocator
//! rotation, from the Blue-scoped feed.
//!
//! A MetaMorpho vault is the *position owner* of its Blue allocations, so every
//! vault-attributed action carries `on_behalf == vault`. That makes rotation
//! visible without any vault-side fetch: a vault supplying market A and
//! withdrawing market B in the same window **is** the curator reallocating —
//! the "rotated into a thin market" sentence a risk team pays for.

use std::collections::{BTreeMap, BTreeSet};

use paralens::morpho::MorphoAction;
use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::markets::occurrences;

/// Signed allocation move of one vault in one market over the window.
#[derive(Debug, Clone, Serialize)]
pub struct AllocationChange {
    pub market_id: String,
    pub supplies: usize,
    pub withdraws: usize,
    /// supply − withdraw USD over priced occurrences; `None` when unpriced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_usd: Option<f64>,
    /// "into" | "out_of" | "churn" — direction of the rotation.
    pub direction: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultRollup {
    pub vault: String,
    /// Registry label ("Steakhouse USDC (steakUSDC)"), or the address.
    pub name: String,
    pub actions_total: usize,
    /// supply − withdraw USD across all its markets, when priced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_flow_usd: Option<f64>,
    /// Per-market rotation, largest absolute move first.
    pub allocation_changes: Vec<AllocationChange>,
    /// Distinct tx signers driving this vault's actions (allocators, keepers,
    /// bundler-routed depositors).
    pub drivers: Vec<String>,
}

/// Build per-vault rollups. `vaults` maps lowercase vault address → display
/// name (from the registry); only actions whose `on_behalf` is a known vault
/// are attributed.
#[must_use]
pub fn build_vaults(
    txs: &[ProtocolTx],
    vaults: &BTreeMap<String, String>,
) -> Vec<VaultRollup> {
    #[derive(Default)]
    struct MarketAcc {
        supplies: usize,
        withdraws: usize,
        supply_usd: f64,
        withdraw_usd: f64,
        any_usd: bool,
    }
    #[derive(Default)]
    struct Acc {
        total: usize,
        markets: BTreeMap<String, MarketAcc>,
        drivers: BTreeSet<String>,
    }
    let mut by_vault: BTreeMap<&str, Acc> = BTreeMap::new();

    for tx in txs {
        if tx.reverted {
            continue;
        }
        // Occurrence USD policy is shared with the market rollups; the vault
        // attribution key is the action's on_behalf, not the tx signer.
        let occs = occurrences(tx);
        for (action, occ) in tx.morpho_actions.iter().zip(occs.iter()) {
            let Some(owner) = &action.on_behalf else {
                continue;
            };
            let Some((vault_key, _)) = vaults.get_key_value(owner.as_str()) else {
                continue;
            };
            let acc = by_vault.entry(vault_key.as_str()).or_default();
            acc.total += 1;
            acc.drivers.insert(tx.signer.clone());
            let m = acc.markets.entry(action.market_id.clone()).or_default();
            match occ.action {
                MorphoAction::Supply | MorphoAction::SupplyCollateral => {
                    m.supplies += 1;
                    if let Some(v) = occ.usd {
                        m.supply_usd += v;
                        m.any_usd = true;
                    }
                }
                MorphoAction::Withdraw | MorphoAction::WithdrawCollateral => {
                    m.withdraws += 1;
                    if let Some(v) = occ.usd {
                        m.withdraw_usd += v;
                        m.any_usd = true;
                    }
                }
                // Borrow/Repay/Liquidate on a vault position are anomalies worth
                // seeing, counted but not flow-signed here.
                _ => {}
            }
        }
    }

    let mut rollups: Vec<VaultRollup> = by_vault
        .into_iter()
        .map(|(vault, acc)| {
            let mut changes: Vec<AllocationChange> = acc
                .markets
                .into_iter()
                .map(|(market_id, m)| {
                    let delta = m.any_usd.then(|| m.supply_usd - m.withdraw_usd);
                    let direction = match delta {
                        Some(d) if d > 0.0 => "into",
                        Some(d) if d < 0.0 => "out_of",
                        _ if m.supplies > 0 && m.withdraws == 0 => "into",
                        _ if m.withdraws > 0 && m.supplies == 0 => "out_of",
                        _ => "churn",
                    }
                    .to_string();
                    AllocationChange {
                        market_id,
                        supplies: m.supplies,
                        withdraws: m.withdraws,
                        delta_usd: delta,
                        direction,
                    }
                })
                .collect();
            changes.sort_by(|a, b| {
                let key = |c: &AllocationChange| {
                    c.delta_usd.map(f64::abs).unwrap_or((c.supplies + c.withdraws) as f64)
                };
                key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal)
            });
            let net = changes
                .iter()
                .filter_map(|c| c.delta_usd)
                .fold(None::<f64>, |acc, d| Some(acc.unwrap_or(0.0) + d));
            VaultRollup {
                vault: vault.to_string(),
                name: vaults.get(vault).cloned().unwrap_or_else(|| vault.to_string()),
                actions_total: acc.total,
                net_flow_usd: net,
                allocation_changes: changes,
                drivers: acc.drivers.into_iter().collect(),
            }
        })
        .collect();
    rollups.sort_by(|a, b| b.actions_total.cmp(&a.actions_total));
    rollups
}
