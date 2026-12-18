//! Headless classification — the library heart of the wallet/protocol pipelines.
//!
//! One transaction in, one classified product row out (`WalletClassifyRowV4` +
//! the `ReplayRecord` needed for multi-tx PnL + the pinned prices observed).
//! No TUI, no printing: callers (the `fetch_wallet` bin, the protocol
//! enrichment loop) supply their own progress reporting and their own
//! balance-diff policy (e.g. rate-limited prestate fetches).

use alloy_primitives::B256;
use anyhow::Context;
use paralens_txn::analysis::{analyze_transaction, AnalyzeOptions};
use paralens_txn::l1_evidence::BalanceDiff;
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l5_composition::intent::IntentKind;
use paralens_txn::l6_economic::policy::{PinnedPrice, PriceSnapshot};
use paralens_txn::reconstruction::{ChainId, ChainProvider};
use paralens_txn::registry::RegistryResolverImpl;

use crate::position_accounting::ReplayRecord;
use crate::presentation::intel_row::{
    wallet_classify_row_v4, WalletClassifyRowV4, WalletRowContext,
};
use crate::presentation::report::merge_latest_prices;

/// Version of the classification engine. Persisted alongside every outcome so a
/// stale row (classified by an older engine) can be detected and re-queued
/// without touching the immutable L0 cache. **Bump this on any change to L1–L6
/// semantics or the row schema** that should invalidate previously-stored facts.
pub const CLASSIFIER_VERSION: u32 = 1;

/// One classified transaction: the product row plus the accounting artifacts.
pub struct ClassifyOutcome {
    pub row: WalletClassifyRowV4,
    pub unclassified: bool,
    /// Finalized economic outcome + coordinates for multi-tx PnL replay. `None`
    /// when analysis failed.
    pub record: Option<ReplayRecord>,
    /// Pinned prices observed for this transaction (merged into the latest-price
    /// map used to mark open lots).
    pub prices: std::collections::BTreeMap<LaneId, PinnedPrice>,
}

/// Headless classification output: the product rows plus the inputs needed to
/// replay multi-transaction PnL.
pub struct HeadlessClassification {
    pub rows: Vec<WalletClassifyRowV4>,
    pub records: Vec<ReplayRecord>,
    pub latest_prices: std::collections::BTreeMap<LaneId, PinnedPrice>,
}

/// Classify one transaction. Analysis failure degrades to an error row
/// (`unclassified: true`) rather than aborting a bulk run.
#[allow(clippy::too_many_arguments)]
pub async fn classify_transaction<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    tx_hash: B256,
    chain_id: ChainId,
    ctx: WalletRowContext,
    balance_diff: Option<BalanceDiff>,
    on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)>,
) -> ClassifyOutcome {
    classify_transaction_priced(
        provider,
        registry,
        rpc_url,
        None,
        tx_hash,
        chain_id,
        ctx,
        balance_diff,
        on_stage,
    )
    .await
}

/// Classify one transaction, optionally with a **pre-built** USD price snapshot
/// injected to skip per-tx RPC pricing. When `price_snapshot` is `Some`, L6 uses
/// it directly and `rpc_url` is ignored for pricing — this is the batch path a
/// chain-scale caller uses to price a whole block window once and reuse it across
/// every transaction.
#[allow(clippy::too_many_arguments)]
pub async fn classify_transaction_priced<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    price_snapshot: Option<&PriceSnapshot>,
    tx_hash: B256,
    chain_id: ChainId,
    ctx: WalletRowContext,
    balance_diff: Option<BalanceDiff>,
    on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)>,
) -> ClassifyOutcome {
    match classify_inner(
        provider,
        registry,
        rpc_url,
        price_snapshot,
        tx_hash,
        chain_id,
        ctx.clone(),
        balance_diff,
        on_stage,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(err) => ClassifyOutcome {
            row: WalletClassifyRowV4::classification_error(tx_hash, &err, ctx),
            unclassified: true,
            record: None,
            prices: std::collections::BTreeMap::new(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
async fn classify_inner<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    price_snapshot: Option<&PriceSnapshot>,
    tx_hash: B256,
    chain_id: ChainId,
    ctx: WalletRowContext,
    balance_diff: Option<BalanceDiff>,
    on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)>,
) -> anyhow::Result<ClassifyOutcome> {
    // An injected snapshot takes over pricing entirely; an empty `rpc_url` means
    // "no pricing at all" (the fast chain pass) — neither hits per-tx RPC.
    let price_rpc_url = if price_snapshot.is_some() || rpc_url.is_empty() {
        None
    } else {
        Some(rpc_url)
    };
    let analysis = analyze_transaction(
        provider,
        tx_hash,
        AnalyzeOptions {
            chain_id,
            registry,
            classifier_version: CLASSIFIER_VERSION,
            price_rpc_url,
            price_snapshot: price_snapshot.cloned(),
            balance_diff,
            on_stage,
        },
    )
    .await?;
    let unclassified = analysis
        .intents
        .iter()
        .all(|intent| intent.kind == IntentKind::UnknownComplexFlow);
    let prices = analysis
        .price_snapshot
        .as_ref()
        .map(|snapshot| snapshot.prices.clone())
        .unwrap_or_default();
    // Pair the finalized outcome with its block coordinates for PnL replay.
    // tx_index is assigned by the caller from run order; block_hash is unused in
    // the report path (no reorg), so zero is fine.
    let record = ReplayRecord {
        chain_id: chain_id.as_u64(),
        block_number: analysis.reconstruction.block_number,
        block_hash: B256::ZERO,
        tx_index: 0,
        report_hash: format!("{tx_hash:#x}"),
        outcome: analysis.economic.clone(),
    };
    Ok(ClassifyOutcome {
        row: wallet_classify_row_v4(&analysis, registry, ctx),
        unclassified,
        record: Some(record),
        prices,
    })
}

/// Classify a list of tx hashes headlessly. `prestate` fetches the ground-truth
/// balance diff per tx via the provider (un-rate-limited — callers needing a
/// limiter should loop [`classify_transaction`] themselves); `progress` receives
/// one line per transaction.
#[allow(clippy::too_many_arguments)]
pub async fn classify_hashes<P: ChainProvider>(
    hashes: &[String],
    wallet_address: &str,
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    prestate: bool,
    progress: Option<&(dyn Fn(String) + Send + Sync)>,
) -> anyhow::Result<HeadlessClassification> {
    let mut rows = Vec::with_capacity(hashes.len());
    let mut records: Vec<ReplayRecord> = Vec::with_capacity(hashes.len());
    let mut latest_prices = std::collections::BTreeMap::new();
    let total = hashes.len();

    for (index, raw) in hashes.iter().enumerate() {
        let tx_hash: B256 = raw
            .parse()
            .with_context(|| format!("invalid tx hash {raw}"))?;
        let ctx = WalletRowContext {
            wallet_address: wallet_address.to_string(),
            tx_index: index as u32,
        };
        let balance_diff = if prestate {
            provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None)
        } else {
            None
        };
        let outcome = classify_transaction(
            provider,
            registry,
            rpc_url,
            tx_hash,
            chain_id,
            ctx,
            balance_diff,
            None,
        )
        .await;
        if let Some(cb) = progress {
            cb(format!(
                "[{}/{total}] {raw} intent={} status={}",
                index + 1,
                outcome.row.intent_label,
                if outcome.unclassified {
                    "unclassified"
                } else {
                    "ok"
                }
            ));
        }
        merge_latest_prices(&mut latest_prices, &outcome.prices);
        if let Some(mut record) = outcome.record {
            record.tx_index = index as u32;
            records.push(record);
        }
        rows.push(outcome.row);
    }

    Ok(HeadlessClassification {
        rows,
        records,
        latest_prices,
    })
}
