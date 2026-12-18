//! The wallet engine — a versioned `analyze_wallet` that turns a wallet's
//! classified transactions into a durable [`WalletAnalysis`].
//!
//! This is the promotion of the wallet layer from report-centric presentation to
//! an engine, layered like the core engine:
//!
//! * **L7 replay** — chronological ordering + block continuity (owned today by
//!   [`build_wallet_intel`]'s `chronological_indices` / `observation_window`,
//!   surfaced here as [`WalletIntelReport::observation`]);
//! * **L8 patterns** — MEV signals, episodes, intent sequences, token continuity
//!   ([`WalletIntelReport`] pattern fields);
//! * **L9 meaning** — the typed [`WalletKind`] verdict ([`kind`]);
//! * **L10 economics** — realized + sellable-unrealized PnL ([`economics`]).
//!
//! [`build_wallet_intel`] remains the pure aggregation kernel; the engine
//! composes it, adds the typed classification and numeric economics, and derives
//! a similarity **feature vector**. Presentation stays a thin renderer over the
//! intel report until the wallet corpus is green, so nothing regresses.

pub mod economics;
pub mod kind;
pub mod positions;

use std::collections::BTreeMap;
use std::str::FromStr;

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};

use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::policy::PinnedPrice;

use crate::position_accounting::replay::ReplayRecord;
use crate::presentation::report::{
    build_wallet_intel, compute_portfolio_pnl, ReportMeta, WalletIntelReport,
};

pub use economics::{
    compute_wallet_economics, compute_wallet_economics_with_positions, WalletEconomics,
    WalletPositions,
};
pub use kind::{classify_wallet, WalletCategory, WalletClassification, WalletKind};
pub use positions::{position_features, PositionFeatures};

/// Bumped whenever the wallet-engine output shape or scoring semantics change,
/// so materialized profiles can be invalidated and recomputed deterministically.
/// Distinct from the per-tx `classifier_version` (which versions the row schema).
pub const WALLET_ENGINE_VERSION: u32 = 2;

/// Inputs the engine needs beyond the classified rows and replay records.
#[derive(Debug, Clone)]
pub struct WalletAnalyzeOptions {
    pub chain_id: u64,
    /// Most recent pinned price per asset lane, used to mark open inventory.
    pub latest_prices: BTreeMap<LaneId, PinnedPrice>,
}

/// The engine's durable verdict for one wallet over an observation window.
///
/// Serialize-only: it embeds the presentation [`WalletIntelReport`] (which is
/// itself serialize-only), so materialized profiles are stored and served as
/// JSON, matching the existing per-wallet profile-serving pattern. The typed
/// sub-parts ([`WalletClassification`], [`WalletEconomics`], [`FeatureVector`])
/// round-trip independently.
#[derive(Debug, Clone, Serialize)]
pub struct WalletAnalysis {
    pub schema_version: u32,
    pub engine_version: u32,
    pub wallet: String,
    pub chain: String,
    pub classification: WalletClassification,
    pub economics: WalletEconomics,
    /// Protocol position state from the same replay that produced `economics`:
    /// terminal balances per `(venue, kind, asset)` plus their trajectories.
    /// Empty for a wallet whose activity carried no position quantities.
    pub positions: WalletPositions,
    /// Structural summary of `positions` — leverage, persistence, retention.
    /// Serialized beside the raw trajectories so a consumer need not re-derive
    /// it, and so the numbers the classifier used are visible in the artifact.
    pub position_features: PositionFeatures,
    pub features: FeatureVector,
    /// The full pattern/aggregation intel this verdict was derived from.
    pub intel: WalletIntelReport,
}

/// A compact, fixed-layout numeric fingerprint for wallet similarity. The order
/// of [`FeatureVector::to_vec`] is stable so vectors are comparable across
/// wallets (cosine / pgvector later).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureVector {
    pub actor_ne_signer_pct: f64,
    pub one_tx_per_block_pct: f64,
    pub flagged_pct: f64,
    pub flash_loan_tx_pct: f64,
    pub cyclic_arbitrage_tx_pct: f64,
    pub arbitrage_intent_pct: f64,
    pub aggregated_swap_pct: f64,
    pub liquidation_intent_pct: f64,
    pub unique_protocols: f64,
    pub unique_intents: f64,
    pub reverted_tx_pct: f64,
    /// Gas spent per net USD moved — an efficiency proxy (0 when net is 0).
    pub gas_to_net_ratio: f64,
    /// Realized PnL bucketed by sign: -1, 0, +1 (kept scale-free for the vector).
    pub realized_pnl_sign: f64,
    // --- Position-derived dimensions ---
    //
    // The eleven dimensions above describe execution: how a wallet trades. These
    // describe capital: what it holds, how levered it is, and whether it stays.
    // A wallet that supplies once and sits for a month is invisible to every
    // dimension above it and fully described by these.
    /// Share of venues where the wallet holds supply *and* debt, 0–1.
    pub levered_venue_pct: f64,
    /// Supply increases that followed a borrow on the same venue. An
    /// alternation count, not a proof of funding — see
    /// [`positions::PositionFeatures`].
    pub supply_after_borrow_cycles: f64,
    /// Share of the window with at least one position open, 0–1.
    pub position_persistence: f64,
    /// Share of positions fully unwound inside the window, 0–1.
    pub position_exit_pct: f64,
    /// Mean `final / peak` exposure across positions, 0–1.
    pub retained_exposure_ratio: f64,
}

impl FeatureVector {
    #[must_use]
    pub fn to_vec(&self) -> Vec<f64> {
        vec![
            self.actor_ne_signer_pct,
            self.one_tx_per_block_pct,
            self.flagged_pct,
            self.flash_loan_tx_pct,
            self.cyclic_arbitrage_tx_pct,
            self.arbitrage_intent_pct,
            self.aggregated_swap_pct,
            self.liquidation_intent_pct,
            self.unique_protocols,
            self.unique_intents,
            self.reverted_tx_pct,
            self.gas_to_net_ratio,
            self.realized_pnl_sign,
            self.levered_venue_pct,
            self.supply_after_borrow_cycles,
            self.position_persistence,
            self.position_exit_pct,
            self.retained_exposure_ratio,
        ]
    }
}

fn feature_vector(
    intel: &WalletIntelReport,
    economics: &WalletEconomics,
    positions: &PositionFeatures,
) -> FeatureVector {
    let k = &intel.kpis;
    let m = &intel.mev_signals;
    let gas_to_net_ratio = if k.total_net_usd.abs() > f64::EPSILON {
        k.total_gas_usd / k.total_net_usd.abs()
    } else {
        0.0
    };
    let realized_pnl_sign = match economics.realized_usd {
        Some(v) if v > 0.0 => 1.0,
        Some(v) if v < 0.0 => -1.0,
        _ => 0.0,
    };
    FeatureVector {
        actor_ne_signer_pct: k.actor_ne_signer_pct,
        one_tx_per_block_pct: k.one_tx_per_block_pct,
        flagged_pct: k.flagged_pct,
        flash_loan_tx_pct: m.flash_loan_tx_pct,
        cyclic_arbitrage_tx_pct: m.cyclic_arbitrage_tx_pct,
        arbitrage_intent_pct: m.arbitrage_intent_pct,
        aggregated_swap_pct: m.aggregated_swap_pct,
        liquidation_intent_pct: m.liquidation_intent_pct,
        unique_protocols: k.unique_protocols as f64,
        unique_intents: k.unique_intents as f64,
        reverted_tx_pct: intel.execution.reverted_tx_pct,
        gas_to_net_ratio,
        realized_pnl_sign,
        levered_venue_pct: positions.levered_venue_pct,
        supply_after_borrow_cycles: positions.supply_after_borrow_cycles as f64,
        position_persistence: positions.position_persistence,
        position_exit_pct: positions.fully_exited_pct,
        retained_exposure_ratio: positions.retained_exposure_ratio,
    }
}

/// Analyze one wallet: compose the pattern intel, typed classification, numeric
/// economics, and feature vector into a versioned [`WalletAnalysis`].
///
/// `facts` are the wallet's classified rows; `records` are the matching finalized
/// L6 replay records (used for PnL). Both may be over any window — the engine is
/// pure and deterministic given its inputs.
#[must_use]
pub fn analyze_wallet(
    meta: &ReportMeta,
    facts: &[crate::presentation::intel_row::WalletClassifyRowV4],
    records: &[ReplayRecord],
    opts: &WalletAnalyzeOptions,
) -> WalletAnalysis {
    let wallet_addr = Address::from_str(meta.wallet.trim()).unwrap_or(Address::ZERO);

    let (economics, positions) = compute_wallet_economics_with_positions(
        wallet_addr,
        opts.chain_id,
        records.to_vec(),
        opts.latest_prices.clone(),
    );

    // Reuse the customer-facing portfolio PnL for the intel report's PnL summary
    // (raw mark), while the engine's own `economics` carries the sellable figure.
    let portfolio = compute_portfolio_pnl(
        wallet_addr,
        opts.chain_id,
        records.to_vec(),
        opts.latest_prices.clone(),
    );
    let intel = build_wallet_intel(meta, facts, Some(&portfolio));
    let position_features = positions::position_features(
        &positions.history,
        positions.first_block,
        positions.last_block,
    );
    let classification = classify_wallet(&intel, &economics, &position_features);
    let features = feature_vector(&intel, &economics, &position_features);

    WalletAnalysis {
        schema_version: 1,
        engine_version: WALLET_ENGINE_VERSION,
        wallet: meta.wallet.clone(),
        chain: meta.chain.clone(),
        classification,
        economics,
        positions,
        position_features,
        features,
        intel,
    }
}
