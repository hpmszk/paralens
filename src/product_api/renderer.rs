//! Product response builder: derives compact, tiered output from engine outputs.

use alloy_primitives::Address;

use crate::engine::{AssetId, ExecutionOutcome, FlowState, GasAccounting, Primitive, Transfer};
use crate::pnl::derived::{compute_derived, ComplexityTier, DerivedMetrics};
use crate::pnl::types::TransactionPnL;
use crate::registry::ProtocolRegistry;
use crate::semantic::{CoreStrategy, SemanticClassification, SemanticStrategy};
use crate::stratergy_topology::TransactionClass;
use crate::FundingStrategy;

use super::contract::*;
use super::validation::validate_product_response;

const ROI_CAPITAL_THRESHOLD_USD: f64 = 1.0;
const SUMMARY_MAX_LEN: usize = 120;
const API_VERSION: &str = "2026-03-18";

fn addr_hex(a: &Address) -> String {
    format!("0x{}", hex::encode(a.as_slice()))
}

fn asset_symbol(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => {
            let hex = hex::encode(addr.as_slice());
            if hex.len() >= 10 {
                format!("0x{}…{}", &hex[..6], &hex[hex.len() - 4..])
            } else {
                format!("0x{hex}")
            }
        }
        AssetId::Nft(addr, id) => {
            let hex = hex::encode(addr.as_slice());
            format!("NFT:0x{}…#{}", &hex[..6.min(hex.len())], id)
        }
        AssetId::Erc1155(addr, id) => {
            let hex = hex::encode(addr.as_slice());
            format!("ERC1155:0x{}…#{}", &hex[..6.min(hex.len())], id)
        }
    }
}

fn asset_ref(asset: &AssetId, decimals: u8) -> AssetRef {
    let (symbol, address) = match asset {
        AssetId::NativeEth => ("ETH".to_string(), None),
        AssetId::Erc20(addr) => (
            asset_symbol(asset),
            Some(format!("0x{}", hex::encode(addr.as_slice()))),
        ),
        AssetId::Nft(addr, _) => (
            asset_symbol(asset),
            Some(format!("0x{}", hex::encode(addr.as_slice()))),
        ),
        AssetId::Erc1155(addr, _) => (
            asset_symbol(asset),
            Some(format!("0x{}", hex::encode(addr.as_slice()))),
        ),
    };
    AssetRef {
        symbol,
        address,
        decimals,
    }
}

/// Map internal complexity tier + route to product tier (1–4).
fn product_tier(
    internal: ComplexityTier,
    route_len: usize,
    largest_component: usize,
) -> (u8, ProductTier) {
    match internal {
        ComplexityTier::Simple => (1, ProductTier::Tier1),
        ComplexityTier::Moderate => {
            if route_len > 2 || largest_component > 5 {
                (3, ProductTier::Tier3)
            } else {
                (2, ProductTier::Tier2)
            }
        }
        ComplexityTier::High => (4, ProductTier::Tier4),
    }
}

/// Single truth label: resolve TxType from semantic + narrative, with contradiction guardrails.
fn resolve_tx_type(
    semantic: &SemanticClassification,
    _derived: Option<&DerivedMetrics>,
) -> (TxType, ConfidenceTier) {
    let sr = &semantic.strategy_result;
    let narrative = &semantic.economic_narrative;
    let core = narrative.strategy.core_strategy;
    let sem = semantic.semantic_strategy;

    // Contradiction guardrail: if semantic and narrative disagree materially, downgrade.
    let narrative_arb = core == CoreStrategy::Arbitrage;
    let semantic_arb = matches!(
        sem,
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage)
    );
    let narrative_liq = core == CoreStrategy::Liquidation;
    let semantic_liq = matches!(
        sem,
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation)
    );

    let contradicts = (narrative_arb && !semantic_arb && sem.is_some())
        || (narrative_liq && !semantic_liq && sem.is_some());

    let confidence = if contradicts || sr.ambiguous {
        ConfidenceTier::Low
    } else {
        match sr.confidence {
            crate::semantic::ClassificationConfidence::High => ConfidenceTier::High,
            crate::semantic::ClassificationConfidence::Medium => ConfidenceTier::Medium,
            crate::semantic::ClassificationConfidence::Low => ConfidenceTier::Low,
        }
    };

    // When contradicting, prefer semantic but avoid "strategy" unless Tier4 evidence.
    let effective_strategy = if contradicts {
        sem
    } else {
        sem.or_else(|| {
            // Fallback from narrative core
            match core {
                CoreStrategy::Arbitrage => Some(SemanticStrategy::Arbitrage),
                CoreStrategy::Swap | CoreStrategy::MultiHopTrade => {
                    Some(SemanticStrategy::SpotTrade)
                }
                CoreStrategy::Liquidation => Some(SemanticStrategy::Liquidation),
                CoreStrategy::BorrowOnly => Some(SemanticStrategy::Borrow),
                CoreStrategy::RepayOnly => Some(SemanticStrategy::Repay),
                CoreStrategy::TransferOnly => Some(SemanticStrategy::OneSidedOutflow),
                CoreStrategy::Unknown => None,
            }
        })
    };

    let tx_type = match effective_strategy {
        Some(SemanticStrategy::OneSidedOutflow) if transfers_only(semantic) => TxType::Transfer,
        Some(SemanticStrategy::SpotTrade) => TxType::Swap,
        Some(SemanticStrategy::Wrap) => TxType::Transfer, // wrap as transfer-like
        Some(SemanticStrategy::Unwrap) => TxType::Transfer,
        Some(SemanticStrategy::Borrow) => TxType::Borrow,
        Some(SemanticStrategy::Repay) => TxType::Repay,
        Some(SemanticStrategy::LiquidityProvision) => TxType::AddLiquidity,
        Some(SemanticStrategy::LiquidityRemoval) => TxType::RemoveLiquidity,
        Some(SemanticStrategy::Arbitrage)
        | Some(SemanticStrategy::FlashLoanArbitrage)
        | Some(SemanticStrategy::FlashLoanLiquidation)
        | Some(SemanticStrategy::Liquidation)
        | Some(SemanticStrategy::LeverageLoop)
        | Some(SemanticStrategy::FlashLoanLeverage) => TxType::Strategy,
        Some(SemanticStrategy::OneSidedOutflow) => TxType::Transfer,
        None => {
            if core == CoreStrategy::TransferOnly || transfers_only(semantic) {
                TxType::Transfer
            } else if core == CoreStrategy::Swap || core == CoreStrategy::MultiHopTrade {
                TxType::Swap
            } else if core == CoreStrategy::Arbitrage {
                TxType::Strategy
            } else {
                TxType::Transfer // safe fallback
            }
        }
    };

    (tx_type, confidence)
}

fn transfers_only(semantic: &SemanticClassification) -> bool {
    let route = &semantic.economic_narrative.route;
    let eg = &semantic.execution_graph;
    route.is_empty()
        && eg.largest_component_size <= 2
        && !semantic
            .economic_narrative
            .strategy
            .capital_model
            .borrowed_capital
}

/// Resolve intent from type + flow.
fn resolve_intent(
    tx_type: TxType,
    semantic: &SemanticClassification,
    transfers: &[Transfer],
) -> (Intent, IntentSource) {
    let initiator = semantic.initiator;
    let has_outflow = transfers.iter().any(|t| t.from == initiator);
    let has_inflow = transfers.iter().any(|t| t.to == initiator);

    match tx_type {
        TxType::Transfer => {
            if has_outflow && !has_inflow {
                (Intent::Send, IntentSource::User)
            } else if has_inflow && !has_outflow {
                (Intent::Receive, IntentSource::ContractInferred)
            } else {
                (Intent::Unknown, IntentSource::ContractInferred)
            }
        }
        TxType::Swap => (Intent::Swap, IntentSource::ContractInferred),
        TxType::Borrow => (Intent::Borrow, IntentSource::ContractInferred),
        TxType::Repay => (Intent::Repay, IntentSource::ContractInferred),
        TxType::Stake | TxType::AddLiquidity => (Intent::Deposit, IntentSource::ContractInferred),
        TxType::Unstake | TxType::RemoveLiquidity => {
            (Intent::Withdraw, IntentSource::ContractInferred)
        }
        TxType::Strategy => (Intent::ManagePosition, IntentSource::ContractInferred),
        _ => (Intent::Unknown, IntentSource::ContractInferred),
    }
}

/// Format summary (<= 120 chars, 1 sentence).
fn format_summary(
    tx_type: TxType,
    intent: Intent,
    value: &ValueBreakdown,
    transfers: &[Transfer],
    pnl: Option<&TransactionPnL>,
    outcome: &ExecutionOutcome,
) -> String {
    if !outcome.is_success() {
        let gas = pnl.map(|p| p.gas_cost_usd).unwrap_or(0.0);
        let s = format!("Transaction failed. Net −${:.2}.", gas.abs());
        return truncate_summary(&s);
    }

    let net = value.net_usd;
    let net_str = if net >= 0.0 {
        format!("+${:.2}", net)
    } else {
        format!("−${:.2}", net.abs())
    };

    let s = match (tx_type, intent) {
        (TxType::Transfer, Intent::Send) => {
            if let (Some(p), Some(_t)) = (pnl, transfers.first()) {
                let asset_net = p.per_asset_net.iter().find(|a| a.usd_value < 0.0);
                if let Some(a) = asset_net {
                    let sym = asset_symbol(&a.asset);
                    let raw = a.net_amount.abs().to_string();
                    let amt = format_amount(&raw, a.decimals);
                    let usd = a.usd_value.abs();
                    format!("Sent {amt} {sym} (${usd:.2}). Net {net_str}.")
                } else {
                    format!("Transfer. Net {net_str}.")
                }
            } else {
                format!("Transfer. Net {net_str}.")
            }
        }
        (TxType::Transfer, Intent::Receive) => format!("Received funds. Net {net_str}."),
        (TxType::Swap, _) => {
            if let Some(p) = pnl {
                let ins: Vec<_> = p
                    .per_asset_net
                    .iter()
                    .filter(|a| a.usd_value < 0.0)
                    .collect();
                let outs: Vec<_> = p
                    .per_asset_net
                    .iter()
                    .filter(|a| a.usd_value > 0.0)
                    .collect();
                if let (Some(in_a), Some(out_a)) = (ins.first(), outs.first()) {
                    let in_sym = asset_symbol(&in_a.asset);
                    let out_sym = asset_symbol(&out_a.asset);
                    let in_usd = in_a.usd_value.abs();
                    let out_usd = out_a.usd_value;
                    format!(
                        "Swapped ${in_usd:.2} {in_sym} → ${out_usd:.2} {out_sym}. Net {net_str}."
                    )
                } else {
                    format!("Swap. Net {net_str}.")
                }
            } else {
                format!("Swap. Net {net_str}.")
            }
        }
        (TxType::Borrow, _) => format!("Borrowed. Net {net_str}."),
        (TxType::Repay, _) => format!("Repaid. Net {net_str}."),
        (TxType::Strategy, _) => format!("Strategy. Net {net_str}."),
        _ => format!("Transaction. Net {net_str}."),
    };
    truncate_summary(&s)
}

fn format_amount(raw: &str, decimals: u8) -> String {
    let divisor = 10f64.powi(decimals as i32);
    let val: f64 = raw.parse().unwrap_or(0.0) / divisor;
    if val >= 1.0 {
        format!("{:.4}", val)
    } else if val >= 0.0001 {
        format!("{:.6}", val)
    } else {
        format!("{:.8}", val)
    }
}

fn funding_type_str(f: &FundingStrategy) -> String {
    match f {
        FundingStrategy::None => "None".to_string(),
        FundingStrategy::PreFunded => "PreFunded".to_string(),
        FundingStrategy::FlashLoan { .. } => "FlashLoan".to_string(),
        FundingStrategy::Mixed => "Mixed".to_string(),
    }
}

fn truncate_summary(s: &str) -> String {
    if s.len() <= SUMMARY_MAX_LEN {
        s.to_string()
    } else {
        format!("{}…", &s[..SUMMARY_MAX_LEN.saturating_sub(1)])
    }
}

/// Build value breakdown from pnl + gas.
fn build_value(
    pnl: Option<&TransactionPnL>,
    _gas: &GasAccounting,
    outcome: &ExecutionOutcome,
) -> (ValueBreakdown, Vec<Warning>) {
    let mut warnings = Vec::new();

    let (asset_flow_usd, gas_usd, protocol_fees_usd, other_fees_usd, valuation_confidence) =
        if let Some(p) = pnl {
            // `TransactionPnL::realized_pnl_usd` is already *net of* gas and flash-loan fees
            // (see `pnl::strategy_rules`). Do not double-count costs here.
            let gas_usd = 0.0;
            let protocol_fees_usd = 0.0;
            let asset_flow_usd = p.realized_pnl_usd;
            let other_fees_usd = 0.0;
            let conf = match p.valuation_confidence.tier {
                crate::pnl::types::ConfidenceTier::High => ValuationConfidence::High,
                crate::pnl::types::ConfidenceTier::Medium => ValuationConfidence::Medium,
                _ => ValuationConfidence::Low,
            };
            (
                asset_flow_usd,
                gas_usd,
                protocol_fees_usd,
                other_fees_usd,
                conf,
            )
        } else {
            warnings.push(Warning {
                code: "valuation_unavailable".to_string(),
                message: "PnL not computed; value breakdown unavailable.".to_string(),
            });
            (0.0, 0.0, 0.0, 0.0, ValuationConfidence::Low)
        };

    let net_usd = if !outcome.is_success() {
        // On reverts we generally only have gas costs. `realized_pnl_usd` already accounts for it.
        asset_flow_usd
    } else {
        asset_flow_usd + gas_usd + protocol_fees_usd + other_fees_usd
    };

    let components = ValueComponents {
        asset_flow_usd,
        gas_usd,
        protocol_fees_usd,
        other_fees_usd,
    };

    (
        ValueBreakdown {
            net_usd,
            components,
            valuation_confidence,
        },
        warnings,
    )
}

/// Build entities from counterparty_addresses + registry.
fn build_entities(
    semantic: &SemanticClassification,
    registry: Option<&dyn ProtocolRegistry>,
) -> Vec<Entity> {
    let mut seen = std::collections::HashSet::new();
    let mut entities = Vec::new();

    for addr in &semantic.counterparty_addresses {
        if seen.contains(addr) {
            continue;
        }
        seen.insert(addr);

        let (label, entity_type) = if let Some(reg) = registry {
            if let Some(info) = reg.lookup_protocol(addr) {
                let et = match info.category {
                    crate::registry::ProtocolCategory::DexRouter => EntityType::Dex,
                    crate::registry::ProtocolCategory::Aggregator => EntityType::Aggregator,
                    crate::registry::ProtocolCategory::Bridge => EntityType::Bridge,
                    crate::registry::ProtocolCategory::Lending => EntityType::Lending,
                    crate::registry::ProtocolCategory::Lst => EntityType::Staking,
                    crate::registry::ProtocolCategory::CexWallet => EntityType::Cex,
                    crate::registry::ProtocolCategory::NftMarketplace => EntityType::NftMarket,
                    _ => EntityType::Contract,
                };
                (Some(info.name), et)
            } else {
                (None, EntityType::Contract)
            }
        } else {
            (None, EntityType::Contract)
        };

        entities.push(Entity {
            address: addr_hex(addr),
            label,
            entity_type,
        });
    }

    entities
}

/// Build counterparty for Tier1 (primary transfer recipient).
fn build_counterparty(to: &Address, registry: Option<&dyn ProtocolRegistry>) -> Counterparty {
    let (label, entity_type) = if let Some(reg) = registry {
        if let Some(info) = reg.lookup_protocol(to) {
            let et = match info.category {
                crate::registry::ProtocolCategory::CexWallet => EntityType::Cex,
                crate::registry::ProtocolCategory::DexRouter => EntityType::Dex,
                crate::registry::ProtocolCategory::Aggregator => EntityType::Aggregator,
                crate::registry::ProtocolCategory::Lending => EntityType::Lending,
                crate::registry::ProtocolCategory::Bridge => EntityType::Bridge,
                _ => EntityType::Contract,
            };
            (Some(info.name), et)
        } else {
            (None, EntityType::Unknown)
        }
    } else {
        (None, EntityType::Unknown)
    };

    Counterparty {
        address: addr_hex(to),
        label,
        entity_type,
    }
}

/// ROI suppression: only expose when capital >= threshold.
fn roi_for_product(capital_deployed_usd: f64, roi_decimal: f64) -> (Option<f64>, Option<Warning>) {
    if capital_deployed_usd < ROI_CAPITAL_THRESHOLD_USD {
        (
            None,
            Some(Warning {
                code: "roi_suppressed_low_capital".to_string(),
                message: format!(
                    "ROI omitted because capital deployed (${:.6}) < ${}.",
                    capital_deployed_usd, ROI_CAPITAL_THRESHOLD_USD
                ),
            }),
        )
    } else {
        (Some(roi_decimal), None)
    }
}

fn timestamp_iso(ts: u64) -> String {
    use std::time::{Duration, UNIX_EPOCH};
    let d = UNIX_EPOCH + Duration::from_secs(ts);
    let datetime = chrono::DateTime::<chrono::Utc>::from(d);
    datetime.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Build product response from engine outputs.
#[allow(clippy::too_many_arguments)]
pub fn build_product_response(
    tx_hash: &str,
    outcome: &ExecutionOutcome,
    gas: &GasAccounting,
    transfers: &[Transfer],
    _flow: &FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    pnl: Option<&TransactionPnL>,
    _class: &TransactionClass,
    block_number: u64,
    block_timestamp: Option<u64>,
    chain: &str,
    registry: Option<&dyn ProtocolRegistry>,
) -> Result<ProductTxResponse, super::validation::ValidationError> {
    let status = outcome.is_success();
    let ts = block_timestamp.unwrap_or(0);
    let timestamp_iso = if ts > 0 {
        timestamp_iso(ts)
    } else {
        "".to_string()
    };

    let derived = pnl.map(|p| compute_derived(p, semantic, gas, outcome));
    let (mut product_tier_num, mut product_tier) = derived
        .as_ref()
        .map(|d| {
            product_tier(
                d.complexity_tier,
                semantic.economic_narrative.route.len(),
                semantic.execution_graph.largest_component_size,
            )
        })
        .unwrap_or_else(|| {
            // No pnl: infer from semantic
            let sr = &semantic.strategy_result;
            let route_len = semantic.economic_narrative.route.len();
            let comp = semantic.execution_graph.largest_component_size;
            let internal = if sr.composite
                || sr.composite_complexity == crate::CompositeComplexity::High
                || comp > 15
            {
                ComplexityTier::High
            } else if !sr.composite && !sr.hybrid && comp <= 5 && route_len <= 2 {
                ComplexityTier::Simple
            } else {
                ComplexityTier::Moderate
            };
            product_tier(internal, route_len, comp)
        });

    // Tier override: if the narrative/derived says arbitrage-like, force Tier4.
    // This prevents “cycle/arbitrage” transactions from being rendered as Tier3 swaps.
    let narrative_core = semantic.economic_narrative.strategy.core_strategy;
    let arbitrage_like = matches!(narrative_core, CoreStrategy::Arbitrage)
        || derived.as_ref().is_some_and(|d| d.is_arbitrage_like);
    if arbitrage_like {
        product_tier_num = 4;
        product_tier = ProductTier::Tier4;
    }

    let (mut tx_type, intent_confidence) = resolve_tx_type(semantic, derived.as_ref());
    let (mut intent, mut intent_source) = resolve_intent(tx_type, semantic, transfers);

    // Guardrail: Tier4 is always a strategy surface (avoid type=swap with Tier4 details).
    if product_tier_num == 4 {
        tx_type = TxType::Strategy;
        intent = Intent::ManagePosition;
        intent_source = IntentSource::ContractInferred;
    }

    let (value, mut warnings) = build_value(pnl, gas, outcome);

    let summary = format_summary(tx_type, intent, &value, transfers, pnl, outcome);

    let entities = build_entities(semantic, registry);

    let failure = if !status {
        let gas_usd = pnl.map(|p| p.gas_cost_usd).unwrap_or(0.0);
        Some(FailureInfo {
            reason: FailureReason::ExecutionReverted,
            stage: Some("execution".to_string()),
            gas_spent_usd: if gas_usd > 0.0 { Some(gas_usd) } else { None },
        })
    } else {
        None
    };

    // ROI suppression
    if let Some(ref d) = derived {
        if let (_, Some(w)) = roi_for_product(d.capital_deployed_usd, d.roi_decimal) {
            warnings.push(w);
        }
    }

    let details = build_tier_details(
        product_tier,
        semantic,
        derived.as_ref(),
        pnl,
        transfers,
        primitives,
        registry,
        &value,
        &warnings,
    );

    let response = ProductTxResponse {
        version: API_VERSION.to_string(),
        tx: TxMeta {
            chain: chain.to_string(),
            hash: tx_hash.to_string(),
            status: if status { "success" } else { "failed" }.to_string(),
            block_number,
            timestamp: ts,
            timestamp_iso,
            initiator: addr_hex(&semantic.initiator),
        },
        complexity_tier: product_tier_num,
        tx_type,
        intent,
        intent_confidence,
        intent_source: Some(intent_source),
        summary,
        value,
        warnings,
        entities,
        failure,
        details,
    };

    validate_product_response(&response)?;
    Ok(response)
}

fn build_tier_details(
    tier: ProductTier,
    semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    transfers: &[Transfer],
    primitives: &[Primitive],
    registry: Option<&dyn ProtocolRegistry>,
    value: &ValueBreakdown,
    _warnings: &[Warning],
) -> TierDetails {
    match tier {
        ProductTier::Tier1 => {
            let t = transfers.first().map_or_else(
                || {
                    // Reverted or no transfers: minimal placeholder
                    Transfer {
                        transfer_id: 0,
                        from: semantic.initiator,
                        to: Address::ZERO,
                        asset: AssetId::NativeEth,
                        amount: alloy_primitives::U256::ZERO,
                        execution_index: 0,
                        call_depth: 0,
                    }
                },
                Clone::clone,
            );
            let asset_ref = asset_ref(&t.asset, 18);
            let usd_val = pnl
                .and_then(|p| {
                    p.per_asset_net
                        .iter()
                        .find(|a| a.asset == t.asset)
                        .map(|a| a.usd_value.abs())
                })
                .unwrap_or(0.0);

            let direction = if semantic.initiator == t.from {
                "outflow"
            } else {
                "inflow"
            };

            let counterparty = if t.to != Address::ZERO {
                Some(build_counterparty(&t.to, registry))
            } else {
                None
            };

            TierDetails::Tier1(Tier1Details {
                transfer: Tier1Transfer {
                    from: addr_hex(&t.from),
                    to: addr_hex(&t.to),
                    asset: asset_ref,
                    amount: t.amount.to_string(),
                    usd_value: usd_val,
                },
                net_effect: Tier1NetEffect {
                    direction: direction.to_string(),
                    net_usd: value.net_usd,
                },
                counterparty,
            })
        }
        ProductTier::Tier2 => {
            let pnl = match pnl {
                Some(p) => p,
                None => {
                    return build_tier_details(
                        ProductTier::Tier1,
                        semantic,
                        derived,
                        pnl,
                        transfers,
                        primitives,
                        registry,
                        value,
                        _warnings,
                    );
                }
            };
            let ins: Vec<_> = pnl
                .per_asset_net
                .iter()
                .filter(|a| a.usd_value < 0.0)
                .collect();
            let outs: Vec<_> = pnl
                .per_asset_net
                .iter()
                .filter(|a| a.usd_value > 0.0)
                .collect();
            let in_leg = ins
                .first()
                .map(|a| Tier2AssetLeg {
                    asset: asset_ref(&a.asset, a.decimals),
                    amount: a.net_amount.abs().to_string(),
                    usd_value: a.usd_value.abs(),
                })
                .unwrap_or_else(|| Tier2AssetLeg {
                    asset: AssetRef {
                        symbol: "?".to_string(),
                        address: None,
                        decimals: 0,
                    },
                    amount: "0".to_string(),
                    usd_value: 0.0,
                });
            let out_leg = outs
                .first()
                .map(|a| Tier2AssetLeg {
                    asset: asset_ref(&a.asset, a.decimals),
                    amount: a.net_amount.to_string(),
                    usd_value: a.usd_value,
                })
                .unwrap_or_else(|| Tier2AssetLeg {
                    asset: AssetRef {
                        symbol: "?".to_string(),
                        address: None,
                        decimals: 0,
                    },
                    amount: "0".to_string(),
                    usd_value: 0.0,
                });

            let protocol_name = semantic
                .counterparty_addresses
                .first()
                .and_then(|a| registry.and_then(|r| r.lookup_protocol(a)))
                .map(|i| i.name)
                .unwrap_or_else(|| "Unknown".to_string());
            let protocol_addr = semantic
                .counterparty_addresses
                .first()
                .map(addr_hex)
                .unwrap_or_else(|| "0x0".to_string());

            let (roi, _) = derived
                .map(|d| roi_for_product(d.capital_deployed_usd, d.roi_decimal))
                .unwrap_or((None, None));

            TierDetails::Tier2(Tier2Details {
                protocol: Tier2Protocol {
                    name: protocol_name,
                    address: protocol_addr,
                    category: "dex".to_string(),
                },
                action: "swap".to_string(),
                assets: Tier2Assets { in_leg, out_leg },
                pricing: None,
                costs: Tier2Costs {
                    gas_usd: pnl.gas_cost_usd,
                    protocol_fees_usd: pnl.flash_loan_fees_usd,
                },
                result: Tier2Result {
                    net_usd: value.net_usd,
                    roi,
                },
            })
        }
        ProductTier::Tier3 => {
            let pnl = match pnl {
                Some(p) => p,
                None => {
                    return build_tier_details(
                        ProductTier::Tier1,
                        semantic,
                        derived,
                        pnl,
                        transfers,
                        primitives,
                        registry,
                        value,
                        _warnings,
                    );
                }
            };
            let route = &semantic.economic_narrative.route;
            let hops: Vec<Tier3Hop> = route
                .iter()
                .map(|s| Tier3Hop {
                    venue: "Unknown".to_string(),
                    in_asset: asset_symbol(&s.input_asset),
                    out_asset: asset_symbol(&s.output_asset),
                })
                .collect();

            let ins: Vec<_> = pnl
                .per_asset_net
                .iter()
                .filter(|a| a.usd_value < 0.0)
                .collect();
            let outs: Vec<_> = pnl
                .per_asset_net
                .iter()
                .filter(|a| a.usd_value > 0.0)
                .collect();
            let in_leg = ins
                .first()
                .map(|a| Tier2AssetLeg {
                    asset: asset_ref(&a.asset, a.decimals),
                    amount: a.net_amount.abs().to_string(),
                    usd_value: a.usd_value.abs(),
                })
                .unwrap_or_else(|| Tier2AssetLeg {
                    asset: AssetRef {
                        symbol: "?".to_string(),
                        address: None,
                        decimals: 0,
                    },
                    amount: "0".to_string(),
                    usd_value: 0.0,
                });
            let out_leg = outs
                .first()
                .map(|a| Tier2AssetLeg {
                    asset: asset_ref(&a.asset, a.decimals),
                    amount: a.net_amount.to_string(),
                    usd_value: a.usd_value,
                })
                .unwrap_or_else(|| Tier2AssetLeg {
                    asset: AssetRef {
                        symbol: "?".to_string(),
                        address: None,
                        decimals: 0,
                    },
                    amount: "0".to_string(),
                    usd_value: 0.0,
                });

            let protocol_name = semantic
                .counterparty_addresses
                .first()
                .and_then(|a| registry.and_then(|r| r.lookup_protocol(a)))
                .map(|i| i.name)
                .unwrap_or_else(|| "Aggregator".to_string());
            let protocol_addr = semantic
                .counterparty_addresses
                .first()
                .map(addr_hex)
                .unwrap_or_else(|| "0x0".to_string());

            TierDetails::Tier3(Tier3Details {
                protocol: Tier2Protocol {
                    name: protocol_name,
                    address: protocol_addr,
                    category: "aggregator".to_string(),
                },
                action: "swap".to_string(),
                route: Tier3Route {
                    hops,
                    hop_count: route.len() as u32,
                },
                assets: Tier2Assets { in_leg, out_leg },
                costs: Tier2Costs {
                    gas_usd: pnl.gas_cost_usd,
                    protocol_fees_usd: pnl.flash_loan_fees_usd,
                },
                result: Tier2Result {
                    net_usd: value.net_usd,
                    roi: None,
                },
            })
        }
        ProductTier::Tier4 => {
            let route = &semantic.economic_narrative.route;
            let hops: Vec<Tier3Hop> = route
                .iter()
                .map(|s| Tier3Hop {
                    venue: "Unknown".to_string(),
                    in_asset: asset_symbol(&s.input_asset),
                    out_asset: asset_symbol(&s.output_asset),
                })
                .collect();

            let strategy_label = match (
                semantic.semantic_strategy,
                semantic.economic_narrative.strategy.core_strategy,
            ) {
                (Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage), _)
                | (_, CoreStrategy::Arbitrage) => "arbitrage",
                (
                    Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation),
                    _,
                )
                | (_, CoreStrategy::Liquidation) => "liquidation",
                (Some(SemanticStrategy::FlashLoanLeverage), _) => "flashloan_leverage",
                (Some(SemanticStrategy::LeverageLoop), _) => "leverage_loop",
                _ => "strategy",
            };

            let status = derived
                .map(|d| {
                    if d.is_failed_attempt {
                        "attempted_failed"
                    } else if d.ambiguous {
                        "inconclusive"
                    } else {
                        "executed"
                    }
                })
                .unwrap_or("inconclusive");

            let conf = derived
                .map(|d| match d.ambiguous {
                    true => ConfidenceTier::Low,
                    false => match semantic.strategy_result.confidence {
                        crate::semantic::ClassificationConfidence::High => ConfidenceTier::High,
                        crate::semantic::ClassificationConfidence::Medium => ConfidenceTier::Medium,
                        _ => ConfidenceTier::Low,
                    },
                })
                .unwrap_or(ConfidenceTier::Low);

            let funding_type =
                funding_type_str(&semantic.economic_narrative.strategy.funding_strategy);
            let capital = derived.map(|d| d.capital_deployed_usd).unwrap_or(0.0);

            let pnl_data = match pnl {
                Some(p) => p,
                None => {
                    return build_tier_details(
                        ProductTier::Tier1,
                        semantic,
                        derived,
                        pnl,
                        transfers,
                        primitives,
                        registry,
                        value,
                        _warnings,
                    );
                }
            };
            let profit_by_asset: Vec<Tier4ProfitByAsset> = pnl_data
                .per_asset_net
                .iter()
                .filter(|a| a.usd_value > 0.0)
                .map(|a| Tier4ProfitByAsset {
                    asset: asset_symbol(&a.asset),
                    usd: a.usd_value,
                })
                .collect();

            let (roi_decimal, _) = derived
                .map(|d| roi_for_product(d.capital_deployed_usd, d.roi_decimal))
                .unwrap_or((None, None));

            let prims: Vec<Tier4Primitive> = primitives
                .iter()
                .take(10)
                .map(|p| Tier4Primitive {
                    primitive_type: format!("{:?}", p.kind).to_lowercase(),
                    protocol: "Unknown".to_string(),
                })
                .collect();

            TierDetails::Tier4(Tier4Details {
                strategy: Tier4Strategy {
                    label: strategy_label.to_string(),
                    status: status.to_string(),
                    confidence: conf,
                },
                funding: Tier4Funding {
                    funding_type,
                    atomic_closure: semantic
                        .economic_narrative
                        .strategy
                        .capital_model
                        .atomic_closure,
                    capital_deployed_usd: capital,
                },
                route: Tier3Route {
                    hops,
                    hop_count: route.len() as u32,
                },
                primitives: prims,
                pnl: Tier4Pnl {
                    // `realized_pnl_usd` is already net of gas + flash-loan fees.
                    net_usd: pnl_data.realized_pnl_usd,
                    execution_pnl_usd: pnl_data.execution_pnl_usd,
                    gas_usd: pnl_data.gas_cost_usd,
                    fees_usd: pnl_data.flash_loan_fees_usd,
                    profit_by_asset_usd: profit_by_asset,
                },
                roi: Tier4Roi {
                    roi_decimal,
                    roi_usd_per_usd_capital: roi_decimal,
                },
            })
        }
    }
}
