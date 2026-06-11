//! Presentation models for transaction-local economic output.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256};
use serde::{Deserialize, Serialize};

use crate::analysis::TransactionAnalysis;
use crate::economic_valuation::{
    asset_display_map, format_asset_quantity, format_fixed_point_amount, subject_cost_quote_value,
    subject_quote_value, subject_received_quote_value, total_cost_quote_value, AssetDisplay,
};
use crate::l2_ledger::tvfg::LaneId;
use crate::l6_economic::delta::InventoryDirection;
use crate::l6_economic::policy::{FixedPointAmount, PriceSnapshot};
use crate::l6_economic::{EconomicRefusalReason, TransactionEconomicOutcome};
use crate::reconstruction::ExecutionOutcome;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMoney {
    pub text: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl DisplayMoney {
    #[must_use]
    pub fn amount(value: &FixedPointAmount) -> Self {
        Self {
            text: format!("${}", trim_decimal(&format_fixed_point_amount(Some(value)))),
            available: true,
            reason: None,
        }
    }

    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            text: "—".to_string(),
            available: false,
            reason: Some(reason.into()),
        }
    }

    #[must_use]
    pub fn zero() -> Self {
        Self {
            text: "$0".to_string(),
            available: true,
            reason: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetLabel {
    pub lane: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValuationState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    pub priced_assets: usize,
    pub total_assets: usize,
    #[serde(default)]
    pub unpriced_assets: Vec<AssetLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_warning: Option<String>,
    #[serde(default)]
    pub refusals: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TxWarning {
    PricingUnavailable,
    UnpricedAssets,
    Reverted,
    IntentActorDiffersFromSigner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxEconomicSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<Address>,
    pub tx_signer: Address,
    pub intent_actor_matches_signer: bool,
    pub fee_usd: DisplayMoney,
    pub inflow_usd: DisplayMoney,
    pub net_usd_before_gas: DisplayMoney,
    pub net_usd_after_gas: DisplayMoney,
    pub valuation: ValuationState,
    pub structural_profit_usd: DisplayMoney,
    #[serde(default)]
    pub warnings: Vec<TxWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletClassifyRowV2 {
    pub schema_version: u32,
    pub hash: String,
    pub intent: String,
    /// Human-readable category for the projected intent (e.g. "Swap (via
    /// aggregator)"). Customer-facing; `intent` keeps the raw enum name.
    #[serde(default)]
    pub intent_label: String,
    pub intent_status: String,
    pub intent_confidence: String,
    pub signer: String,
    pub actor: String,
    pub block_number: u64,
    /// Unix timestamp of the block, when resolved by the report layer. `0` means
    /// "not resolved" (the engine does not fetch this).
    #[serde(default)]
    pub block_timestamp: u64,
    /// `YYYY-MM-DD` (UTC) derived from `block_timestamp`, or empty if unresolved.
    #[serde(default)]
    pub date: String,
    pub reverted: bool,
    /// Tokens received by the elected actor, formatted "amount SYMBOL" and joined
    /// with ", " when multiple. Empty when nothing flowed in.
    #[serde(default)]
    pub token_in: String,
    /// Tokens sent by the elected actor, formatted like `token_in`.
    #[serde(default)]
    pub token_out: String,
    pub fee_usd: DisplayMoney,
    pub received_usd: DisplayMoney,
    pub net_tx_usd: DisplayMoney,
    pub priced: String,
    #[serde(default)]
    pub flags: Vec<String>,
    pub motifs: String,
    pub fragments: String,
    pub gas_native: String,
    /// `https://etherscan.io/tx/0x...` for one-click drill-down.
    #[serde(default)]
    pub etherscan_url: String,
    #[serde(default)]
    pub unpriced_assets: Vec<AssetLabel>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub refusals: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_pnl_usd: Option<String>,
}

impl WalletClassifyRowV2 {
    pub const SCHEMA_VERSION: u32 = 3;
}

#[must_use]
pub fn economic_subject(analysis: &TransactionAnalysis) -> Option<Address> {
    analysis
        .intent_composition
        .projected_intent
        .actor
        .or(analysis.l3.attribution.authority_subject)
        .or(Some(analysis.evidence.tx.from))
}

#[must_use]
pub fn tx_economic_summary(analysis: &TransactionAnalysis) -> TxEconomicSummary {
    let subject = economic_subject(analysis);
    let tx_signer = analysis.evidence.tx.from;
    let price_snapshot = analysis.price_snapshot.as_ref();
    let asset_display = asset_display_map(analysis.evidence.tx.chain_id, &analysis.evidence);
    let reverted = matches!(analysis.reconstruction.outcome, ExecutionOutcome::Reverted { .. });
    let unpriced_assets =
        subject.map_or_else(Vec::new, |subject| unpriced_assets_for_subject(
            &analysis.economic,
            subject,
            &asset_display,
        ));
    let has_unpriced_assets = !unpriced_assets.is_empty();

    let fee_usd = total_cost_quote_value(&analysis.economic, price_snapshot)
        .as_ref()
        .map(DisplayMoney::amount)
        .unwrap_or_else(|| {
            unavailable_money_reason(
                price_snapshot,
                analysis.price_warning.as_deref(),
                "gas price unavailable",
            )
        });

    let inflow_usd = if reverted {
        DisplayMoney::unavailable("reverted transaction")
    } else {
        subject
            .and_then(|subject| subject_received_quote_value(&analysis.economic, subject))
            .as_ref()
            .map(DisplayMoney::amount)
            .unwrap_or_else(|| {
                if has_unpriced_assets {
                    DisplayMoney::unavailable("subject has unpriced assets")
                } else if subject.is_some() {
                    DisplayMoney::zero()
                } else {
                    DisplayMoney::unavailable("no economic subject")
                }
            })
    };

    let net_usd_before_gas = if reverted {
        DisplayMoney::unavailable("reverted transaction")
    } else {
        net_before_gas(&analysis.economic, subject, has_unpriced_assets)
    };

    let net_usd_after_gas = if reverted {
        DisplayMoney::unavailable("reverted transaction")
    } else {
        net_after_gas(
            &analysis.economic,
            price_snapshot,
            subject,
            has_unpriced_assets,
        )
    };

    let valuation = valuation_state(
        &analysis.economic,
        price_snapshot,
        analysis.price_warning.clone(),
        subject,
        unpriced_assets,
    );
    let mut warnings = Vec::new();
    if analysis.price_warning.is_some() {
        warnings.push(TxWarning::PricingUnavailable);
    }
    if !valuation.unpriced_assets.is_empty() {
        warnings.push(TxWarning::UnpricedAssets);
    }
    if reverted {
        warnings.push(TxWarning::Reverted);
    }
    if subject.is_some_and(|subject| subject != tx_signer) {
        warnings.push(TxWarning::IntentActorDiffersFromSigner);
    }

    TxEconomicSummary {
        subject,
        tx_signer,
        intent_actor_matches_signer: subject == Some(tx_signer),
        fee_usd,
        inflow_usd,
        net_usd_before_gas,
        net_usd_after_gas,
        valuation,
        structural_profit_usd: structural_profit_usd(analysis, price_snapshot),
        warnings,
    }
}

/// Tokens that flowed in and out of the elected actor, each formatted as
/// `"amount SYMBOL"` and joined with `", "` when multiple assets move on the
/// same side. Returns `(token_in, token_out)`.
///
/// Reuses the same `asset_display_map` + `inventory_deltas` the valuation path
/// already builds, so this is a pure projection — no extra RPC, no engine change.
#[must_use]
pub fn subject_token_flows(analysis: &TransactionAnalysis) -> (String, String) {
    let Some(subject) = economic_subject(analysis) else {
        return (String::new(), String::new());
    };
    let labels = asset_display_map(analysis.evidence.tx.chain_id, &analysis.evidence);

    let mut inflows: Vec<String> = Vec::new();
    let mut outflows: Vec<String> = Vec::new();
    for delta in &analysis.economic.inventory_deltas {
        if delta.subject != subject {
            continue;
        }
        let display = labels.get(&delta.asset);
        let label = display
            .map(|d| d.label.clone())
            .unwrap_or_else(|| format!("{:?}", delta.asset));
        let decimals = display.and_then(|d| d.decimals);
        let amount = format_asset_quantity(delta.quantity, decimals, 6);
        let formatted = format!("{amount} {label}");
        match delta.direction {
            InventoryDirection::Inflow => inflows.push(formatted),
            InventoryDirection::Outflow => outflows.push(formatted),
        }
    }
    (inflows.join(", "), outflows.join(", "))
}

#[must_use]
pub fn wallet_classify_row(analysis: &TransactionAnalysis) -> WalletClassifyRowV2 {
    let summary = tx_economic_summary(analysis);
    let intent = &analysis.intent_composition.projected_intent;
    let reverted = matches!(analysis.reconstruction.outcome, ExecutionOutcome::Reverted { .. });
    let flags = row_flags(&summary, reverted);
    let (token_in, token_out) = subject_token_flows(analysis);
    let hash = format!("{:#x}", analysis.evidence.tx.hash);
    let etherscan_url = format!("https://etherscan.io/tx/{hash}");
    WalletClassifyRowV2 {
        schema_version: WalletClassifyRowV2::SCHEMA_VERSION,
        intent: format!("{:?}", intent.kind),
        intent_label: crate::presentation::report::intent_label(intent.kind).to_string(),
        intent_status: format!("{:?}", intent.status),
        intent_confidence: format!("{:?}", intent.confidence),
        signer: format!("{:?}", summary.tx_signer),
        actor: summary
            .subject
            .map(|actor| format!("{actor:?}"))
            .unwrap_or_else(|| "—".to_string()),
        block_number: analysis.reconstruction.block_number,
        block_timestamp: 0,
        date: String::new(),
        reverted,
        token_in,
        token_out,
        etherscan_url,
        hash,
        fee_usd: summary.fee_usd.clone(),
        received_usd: summary.inflow_usd.clone(),
        net_tx_usd: summary.net_usd_after_gas.clone(),
        priced: format!(
            "{}/{}",
            summary.valuation.priced_assets, summary.valuation.total_assets
        ),
        flags,
        motifs: motifs_compact(analysis),
        fragments: fragments_compact(analysis),
        gas_native: analysis.reconstruction.gas.total_cost().to_string(),
        unpriced_assets: summary.valuation.unpriced_assets.clone(),
        warnings: summary
            .warnings
            .iter()
            .map(|warning| format!("{warning:?}"))
            .collect(),
        refusals: summary.valuation.refusals.clone(),
        legacy_pnl_usd: None,
    }
}

fn net_before_gas(
    outcome: &TransactionEconomicOutcome,
    subject: Option<Address>,
    has_unpriced_assets: bool,
) -> DisplayMoney {
    let Some(subject) = subject else {
        return DisplayMoney::unavailable("no economic subject");
    };
    match subject_quote_value(outcome, subject) {
        Some(ref amount) if has_unpriced_assets => {
            let (priced, total) = priced_asset_counts(outcome, subject);
            DisplayMoney {
                text: format!(
                    "{} ({}/{} tokens priced)",
                    format!("${}", trim_decimal(&format_fixed_point_amount(Some(amount)))),
                    priced,
                    total,
                ),
                available: true,
                reason: Some("partial — unpriced assets excluded".into()),
            }
        }
        Some(ref amount) => DisplayMoney::amount(amount),
        None if has_unpriced_assets => DisplayMoney::unavailable("subject has unpriced assets"),
        None => DisplayMoney::zero(),
    }
}

fn net_after_gas(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
    subject: Option<Address>,
    has_unpriced_assets: bool,
) -> DisplayMoney {
    let Some(subject) = subject else {
        return DisplayMoney::unavailable("no economic subject");
    };
    let mut net = subject_quote_value(outcome, subject).unwrap_or(FixedPointAmount {
        value: I256::ZERO,
        scale: 8,
    });
    if let Some(cost) = subject_cost_quote_value(outcome, price_snapshot, subject) {
        if net.scale == cost.scale {
            net.value -= cost.value;
        }
    } else if !outcome.costs.is_empty() {
        return unavailable_money_reason(price_snapshot, None, "gas price unavailable");
    }
    if has_unpriced_assets {
        let (priced, total) = priced_asset_counts(outcome, subject);
        DisplayMoney {
            text: format!(
                "{} ({}/{} tokens priced)",
                format!("${}", trim_decimal(&format_fixed_point_amount(Some(&net)))),
                priced,
                total,
            ),
            available: true,
            reason: Some("partial — unpriced assets excluded from net".into()),
        }
    } else {
        DisplayMoney::amount(&net)
    }
}

fn valuation_state(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
    price_warning: Option<String>,
    subject: Option<Address>,
    unpriced_assets: Vec<AssetLabel>,
) -> ValuationState {
    let total_assets = subject.map_or(0, |subject| {
        outcome
            .inventory_deltas
            .iter()
            .filter(|delta| delta.subject == subject)
            .map(|delta| delta.asset)
            .collect::<BTreeSet<_>>()
            .len()
    });
    let priced_assets = subject.map_or(0, |subject| {
        outcome
            .priced_deltas
            .iter()
            .filter(|priced| priced.inventory_delta.subject == subject)
            .map(|priced| priced.inventory_delta.asset)
            .collect::<BTreeSet<_>>()
            .len()
    });
    ValuationState {
        snapshot_id: price_snapshot.map(|snapshot| snapshot.snapshot_id.clone()),
        priced_assets,
        total_assets,
        unpriced_assets,
        price_warning,
        refusals: outcome
            .refusals
            .iter()
            .filter(|refusal| {
                !matches!(
                    refusal.reason,
                    EconomicRefusalReason::RealizedPnlRequiresMultiTransactionState
                        | EconomicRefusalReason::UnrealizedPnlRequiresMultiTransactionState
                )
            })
            .map(|refusal| match &refusal.details {
                Some(details) => format!("{:?}: {details}", refusal.reason),
                None => format!("{:?}", refusal.reason),
            })
            .collect(),
    }
}

fn priced_asset_counts(outcome: &TransactionEconomicOutcome, subject: Address) -> (usize, usize) {
    let total: BTreeSet<_> = outcome
        .inventory_deltas
        .iter()
        .filter(|d| d.subject == subject)
        .map(|d| d.asset)
        .collect();
    let priced: BTreeSet<_> = outcome
        .priced_deltas
        .iter()
        .filter(|p| p.inventory_delta.subject == subject)
        .map(|p| p.inventory_delta.asset)
        .collect();
    (priced.len(), total.len())
}

fn unpriced_assets_for_subject(
    outcome: &TransactionEconomicOutcome,
    subject: Address,
    labels: &BTreeMap<LaneId, AssetDisplay>,
) -> Vec<AssetLabel> {
    let priced: BTreeSet<_> = outcome
        .priced_deltas
        .iter()
        .filter(|priced| priced.inventory_delta.subject == subject)
        .map(|priced| priced.inventory_delta.asset)
        .collect();
    let mut unpriced = outcome
        .inventory_deltas
        .iter()
        .filter(|delta| delta.subject == subject)
        .filter(|delta| !priced.contains(&delta.asset))
        .map(|delta| AssetLabel {
            lane: format!("{:?}", delta.asset),
            label: labels
                .get(&delta.asset)
                .map(|display| display.label.clone())
                .unwrap_or_else(|| format!("{:?}", delta.asset)),
        })
        .collect::<Vec<_>>();
    unpriced.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.lane.cmp(&b.lane)));
    unpriced.dedup_by(|a, b| a.lane == b.lane);
    unpriced
}

fn structural_profit_usd(
    analysis: &TransactionAnalysis,
    price_snapshot: Option<&PriceSnapshot>,
) -> DisplayMoney {
    if analysis.economic.structural_profit.is_empty() {
        return DisplayMoney::zero();
    }
    let Some(snapshot) = price_snapshot else {
        return DisplayMoney::unavailable("no price snapshot");
    };
    let mut total: Option<FixedPointAmount> = None;
    for profit in &analysis.economic.structural_profit {
        let Some(price) = snapshot.price_for(profit.asset) else {
            return DisplayMoney::unavailable("structural profit has unpriced asset");
        };
        let Ok(quantity) = I256::try_from(profit.amount) else {
            return DisplayMoney::unavailable("structural profit amount too large");
        };
        let divisor = I256::try_from(pow10(price.asset_decimals)).expect("10^decimals fits");
        let value = FixedPointAmount {
            value: quantity * price.price.value / divisor,
            scale: price.price.scale,
        };
        total = Some(match total {
            None => value,
            Some(mut current) => {
                if current.scale == value.scale {
                    current.value += value.value;
                }
                current
            }
        });
    }
    total
        .as_ref()
        .map(DisplayMoney::amount)
        .unwrap_or_else(DisplayMoney::zero)
}

fn row_flags(summary: &TxEconomicSummary, reverted: bool) -> Vec<String> {
    let mut flags = Vec::new();
    if reverted {
        flags.push("revert".to_string());
    }
    if summary.valuation.price_warning.is_some() {
        flags.push("pricing".to_string());
    }
    if !summary.valuation.unpriced_assets.is_empty() {
        flags.push("unpriced".to_string());
    }
    if !summary.intent_actor_matches_signer {
        flags.push("actor".to_string());
    }
    if flags.is_empty() {
        flags.push("ok".to_string());
    }
    flags
}

fn motifs_compact(analysis: &TransactionAnalysis) -> String {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for motif in &analysis.l4.motifs {
        *kinds.entry(format!("{:?}", motif.kind)).or_default() += 1;
    }
    compact_counts(kinds)
}

fn fragments_compact(analysis: &TransactionAnalysis) -> String {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for fragment in &analysis.intent_composition.fragments {
        *kinds.entry(format!("{:?}", fragment.kind)).or_default() += 1;
    }
    compact_counts(kinds)
}

fn compact_counts(kinds: BTreeMap<String, usize>) -> String {
    if kinds.is_empty() {
        return "—".to_string();
    }
    kinds
        .into_iter()
        .map(|(kind, count)| {
            if count > 1 {
                format!("{kind}×{count}")
            } else {
                kind
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn unavailable_money_reason(
    price_snapshot: Option<&PriceSnapshot>,
    price_warning: Option<&str>,
    fallback: &str,
) -> DisplayMoney {
    if let Some(warning) = price_warning {
        DisplayMoney::unavailable(format!("pricing unavailable: {warning}"))
    } else if price_snapshot.is_none() {
        DisplayMoney::unavailable("no price snapshot")
    } else {
        DisplayMoney::unavailable(fallback)
    }
}

fn trim_decimal(value: &str) -> String {
    let Some((whole, fraction)) = value.split_once('.') else {
        return value.to_string();
    };
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

fn pow10(decimals: u8) -> I256 {
    let mut value = I256::try_from(1u8).expect("one fits");
    for _ in 0..decimals {
        value *= I256::try_from(10u8).expect("ten fits");
    }
    value
}
