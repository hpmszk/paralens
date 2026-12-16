//! Discovery completeness — the L0.1 oracle.
//!
//! Deep discovery ([`paralens_txn::discovery`]) unions three capture paths; this
//! module proves the result is *complete* where an independent count exists
//! and states coverage honestly where one doesn't:
//!
//! * **Sent transactions** have an exact independent count — the account
//!   nonce. `nonce(end) − nonce(start)` must equal the number of discovered
//!   wallet-signed transactions, hard equality, no tolerance. One legitimate
//!   exception exists: an **EIP-7702 delegation** consumes the authority's
//!   nonce without a sent transaction. Nonce-slot accounting (each sent tx's
//!   nonce is captured at discovery) pins the consumed-but-txless slots and
//!   reports them explicitly instead of failing the run; a slot consumed by a
//!   delegation is indistinguishable from a dropped transaction at this layer,
//!   so the report says exactly that.
//! * **Participant transactions** (log/trace capture) have no chain-side
//!   count; the report states how many each path found and how many the
//!   keep-policy filtered, so a gap is visible rather than silent.
//!
//! [`DiscoveryTruth`] follows the reconciliation `BalanceTruth` pattern: an
//! archive-RPC implementation for live runs, a map-backed fixture for
//! hermetic tests.

use alloy_primitives::Address;
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use std::collections::HashMap;

use paralens_txn::discovery::DiscoveryCounts;

#[async_trait]
pub trait DiscoveryTruth: Send + Sync {
    /// `eth_getTransactionCount(wallet)` at the *end state* of `block` — the
    /// number of transactions the account had sent after that block executed.
    async fn sent_count(&self, wallet: Address, block: u64) -> Result<u64>;
}

/// Live truth from an archive JSON-RPC endpoint.
#[derive(Clone)]
pub struct RpcDiscoveryTruth {
    client: reqwest::Client,
    url: String,
}

impl RpcDiscoveryTruth {
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            url: url.into(),
        }
    }
}

#[async_trait]
impl DiscoveryTruth for RpcDiscoveryTruth {
    async fn sent_count(&self, wallet: Address, block: u64) -> Result<u64> {
        let body = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "eth_getTransactionCount",
            "params": [
                format!("0x{}", hex::encode(wallet.as_slice())),
                format!("0x{block:x}")
            ],
        });
        let value: serde_json::Value = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .context("eth_getTransactionCount send")?
            .json()
            .await
            .context("eth_getTransactionCount decode")?;
        if let Some(err) = value.get("error") {
            return Err(anyhow!("eth_getTransactionCount error: {err}"));
        }
        let s = value
            .get("result")
            .and_then(|r| r.as_str())
            .ok_or_else(|| anyhow!("eth_getTransactionCount: missing result"))?;
        let s = s.strip_prefix("0x").unwrap_or(s);
        u64::from_str_radix(s, 16).with_context(|| format!("parse nonce from {s}"))
    }
}

/// Offline, map-backed truth for hermetic tests. Unknown lookups are an error
/// (a completeness claim must never rest on a defaulted count).
#[derive(Debug, Clone, Default)]
pub struct FixtureDiscoveryTruth {
    counts: HashMap<(Address, u64), u64>,
}

impl FixtureDiscoveryTruth {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_sent_count(&mut self, wallet: Address, block: u64, count: u64) {
        self.counts.insert((wallet, block), count);
    }
}

#[async_trait]
impl DiscoveryTruth for FixtureDiscoveryTruth {
    async fn sent_count(&self, wallet: Address, block: u64) -> Result<u64> {
        self.counts
            .get(&(wallet, block))
            .copied()
            .ok_or_else(|| anyhow!("no fixture sent_count for ({wallet:#x}, {block})"))
    }
}

/// The completeness report — a first-class output of every deep-discovery run.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CompletenessReport {
    pub wallet: String,
    pub from_block: u64,
    /// Exclusive end of the checked window (the last discovered block + 1 when
    /// the fetch ran to the tip).
    pub to_block_excl: u64,
    /// Independent count: `nonce(to_block_excl − 1) − nonce(from_block − 1)`.
    pub expected_sent: u64,
    /// Wallet-signed transactions the discovery stream found.
    pub discovered_sent: u64,
    /// The hard-equality verdict. `None` when the window was truncated by a
    /// fetch limit — a truncated window has no completeness claim to make.
    pub sent_complete: Option<bool>,
    /// Nonce slots in the window consumed without a discovered sent
    /// transaction — EIP-7702 delegation signatures (or, indistinguishably at
    /// this layer, dropped transactions; the note says which reading applies).
    pub missing_nonce_slots: Vec<u64>,
    /// Per-capture-path totals, including everything the keep-policy filtered.
    pub counts: DiscoveryCounts,
    /// Honest caveat when the verdict is absent or negative.
    pub note: String,
}

/// Build the report for a discovery run over `[from_block, to_block_excl)`.
/// `truncated` must be true when the fetch stopped early on a tx limit — the
/// nonce check is then reported but not asserted. `sent_nonces` are the
/// discovered sent txs' account nonces (empty when the chunks predate nonce
/// capture — slot accounting is then unavailable and a shortfall fails hard).
pub async fn build_completeness_report(
    truth: &dyn DiscoveryTruth,
    wallet: Address,
    from_block: u64,
    to_block_excl: u64,
    counts: DiscoveryCounts,
    sent_nonces: &[u64],
    truncated: bool,
) -> Result<CompletenessReport> {
    let start = if from_block == 0 {
        0
    } else {
        truth.sent_count(wallet, from_block - 1).await?
    };
    let end = truth
        .sent_count(wallet, to_block_excl.saturating_sub(1))
        .await?;
    let expected_sent = end.saturating_sub(start);
    let discovered_sent = counts.sent as u64;

    let mut missing_nonce_slots = Vec::new();
    let (sent_complete, note) = if truncated {
        (
            None,
            "window truncated by fetch limit — no completeness claim; expected_sent covers \
             the full window, discovered_sent only the fetched part"
                .to_string(),
        )
    } else if expected_sent == discovered_sent {
        (Some(true), String::new())
    } else if discovered_sent > expected_sent {
        (
            Some(false),
            format!(
                "discovered {} more sent transaction(s) than the nonce allows — \
                 double-counting in the discovery pipeline",
                discovered_sent - expected_sent
            ),
        )
    } else {
        // Shortfall: account for every nonce slot in the window. A slot with
        // no HyperSync-visible sent tx is an EIP-7702 delegation signature —
        // the authority's nonce is consumed without a transaction from it.
        let have: std::collections::BTreeSet<u64> = sent_nonces.iter().copied().collect();
        let slots_accountable = have.len() == counts.sent // every sent tx carried a nonce, no dupes
            && have.iter().all(|n| *n >= start && *n < end);
        if slots_accountable {
            missing_nonce_slots = (start..end).filter(|n| !have.contains(n)).collect();
            (
                Some(true),
                format!(
                    "{} nonce slot(s) consumed without a sent transaction — EIP-7702 \
                     delegation signature(s). A silently dropped transaction is \
                     indistinguishable from a delegation at this layer; spot-check a listed \
                     slot on-chain if completeness is contractual",
                    missing_nonce_slots.len()
                ),
            )
        } else {
            (
                Some(false),
                format!(
                    "discovery dropped {} signed transaction(s) and nonce-slot accounting is \
                     unavailable (refetch with --refresh to capture nonces) — the stream is \
                     incomplete and downstream numbers cannot be trusted",
                    expected_sent - discovered_sent
                ),
            )
        }
    };

    Ok(CompletenessReport {
        wallet: format!("{wallet:#x}"),
        from_block,
        to_block_excl,
        expected_sent,
        discovered_sent,
        sent_complete,
        missing_nonce_slots,
        counts,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wallet() -> Address {
        Address::repeat_byte(0x11)
    }

    fn counts(sent: usize) -> DiscoveryCounts {
        DiscoveryCounts {
            direct: sent,
            sent,
            ..Default::default()
        }
    }

    /// Truth with 10 sent before the window and 15 after: 5 expected in-window
    /// (nonce slots 10..15).
    fn window_truth() -> FixtureDiscoveryTruth {
        let mut truth = FixtureDiscoveryTruth::new();
        truth.set_sent_count(wallet(), 99, 10);
        truth.set_sent_count(wallet(), 199, 15);
        truth
    }

    #[tokio::test]
    async fn exact_nonce_match_is_complete() {
        let truth = window_truth();
        let report = build_completeness_report(
            &truth,
            wallet(),
            100,
            200,
            counts(5),
            &[10, 11, 12, 13, 14],
            false,
        )
        .await
        .unwrap();
        assert_eq!(report.expected_sent, 5);
        assert_eq!(report.sent_complete, Some(true));
        assert!(report.missing_nonce_slots.is_empty());
    }

    #[tokio::test]
    async fn shortfall_without_nonce_data_fails_hard() {
        let truth = window_truth();
        let report = build_completeness_report(&truth, wallet(), 100, 200, counts(4), &[], false)
            .await
            .unwrap();
        assert_eq!(report.sent_complete, Some(false));
        assert!(report.note.contains("dropped 1 signed"));
    }

    #[tokio::test]
    async fn delegation_slot_is_accounted_not_failed() {
        // 5 slots expected, 4 sent txs discovered with nonces 10,11,13,14 —
        // slot 12 was consumed by an EIP-7702 delegation signature.
        let truth = window_truth();
        let report = build_completeness_report(
            &truth,
            wallet(),
            100,
            200,
            counts(4),
            &[10, 11, 13, 14],
            false,
        )
        .await
        .unwrap();
        assert_eq!(report.sent_complete, Some(true));
        assert_eq!(report.missing_nonce_slots, vec![12]);
        assert!(report.note.contains("EIP-7702"));
    }

    #[tokio::test]
    async fn out_of_window_nonces_disable_slot_accounting() {
        // A discovered nonce outside [start, end) means the slot bookkeeping
        // is inconsistent — the shortfall must fail hard, not be excused.
        let truth = window_truth();
        let report = build_completeness_report(
            &truth,
            wallet(),
            100,
            200,
            counts(4),
            &[9, 11, 13, 14],
            false,
        )
        .await
        .unwrap();
        assert_eq!(report.sent_complete, Some(false));
    }

    #[tokio::test]
    async fn overcount_always_fails() {
        let truth = window_truth();
        let report = build_completeness_report(
            &truth,
            wallet(),
            100,
            200,
            counts(6),
            &[10, 11, 12, 13, 14, 14],
            false,
        )
        .await
        .unwrap();
        assert_eq!(report.sent_complete, Some(false));
        assert!(report.note.contains("double-counting"));
    }

    #[tokio::test]
    async fn truncated_window_makes_no_claim() {
        let truth = window_truth();
        let report =
            build_completeness_report(&truth, wallet(), 100, 200, counts(3), &[10, 11, 12], true)
                .await
                .unwrap();
        assert_eq!(report.sent_complete, None);
        assert!(report.note.contains("truncated"));
    }

    #[tokio::test]
    async fn genesis_window_uses_zero_start() {
        let mut truth = FixtureDiscoveryTruth::new();
        truth.set_sent_count(wallet(), 199, 7);
        let report = build_completeness_report(
            &truth,
            wallet(),
            0,
            200,
            counts(7),
            &[0, 1, 2, 3, 4, 5, 6],
            false,
        )
        .await
        .unwrap();
        assert_eq!(report.expected_sent, 7);
        assert_eq!(report.sent_complete, Some(true));
    }

    #[tokio::test]
    async fn fixture_refuses_unknown_lookups() {
        let truth = FixtureDiscoveryTruth::new();
        let err =
            build_completeness_report(&truth, wallet(), 100, 200, counts(0), &[], false).await;
        assert!(
            err.is_err(),
            "a completeness claim never rests on a default"
        );
    }
}
