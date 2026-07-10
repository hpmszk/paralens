//! `ProtocolTx` — the lean per-transaction record the protocol aggregation runs
//! on, plus a loader from a `fetch_wallet` report CSV.
//!
//! The intended pipeline: run `fetch_wallet <protocol-contract> --report <dir>`
//! (which uses the same HyperSync machinery, pointed at the protocol's contract
//! set) to classify every transaction touching the protocol, then load the
//! resulting `wallet_report.csv` here and aggregate it into protocol
//! intelligence. Every field is best-effort — a stale or unpriced report simply
//! yields `None` for the missing signals, and the aggregation degrades
//! gracefully rather than lying.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};

/// One classified transaction that touched a protocol.
#[derive(Debug, Clone)]
pub struct ProtocolTx {
    pub tx_hash: String,
    pub block: u64,
    /// `YYYY-MM-DD` (UTC), when resolved.
    pub date: String,
    /// The initiating EOA (`tx.from`) — the protocol user.
    pub signer: String,
    /// The elected economic actor (may equal the signer, a router, or the
    /// protocol contract itself).
    pub actor: String,
    /// Raw intent category, e.g. "LendingDeposit" / "Borrow" / "Transfer".
    pub intent: String,
    /// Customer-facing intent label.
    pub intent_label: String,
    pub reverted: bool,
    /// Net USD to the actor before gas, when priced.
    pub net_usd: Option<f64>,
    /// Realized PnL in USD for this tx, when computed.
    pub realized_pnl_usd: Option<f64>,
    /// Top-level call target.
    pub tx_to: String,
    /// The address `fetch_wallet` was run on (the protocol contract, in the
    /// intended pipeline).
    pub scoped_address: String,
    /// Registry protocols touched (pipe-separated in the CSV).
    pub protocols: Vec<String>,
    /// Contract addresses called (pipe-separated in the CSV).
    pub contracts_called: Vec<String>,
    pub tokens_in: Vec<String>,
    pub tokens_out: Vec<String>,
    pub behavioral_tags: Vec<String>,
    /// Typed Morpho actions in this tx (parsed from the aligned pipe-joined
    /// CSV columns). Empty when the feed predates schema 91 or the tx is
    /// non-Morpho.
    pub morpho_actions: Vec<TxMorphoAction>,
    /// Top-level 4-byte call selector (lowercase hex, e.g. "0xd8eabcb8") —
    /// the only signal for *reverted* actions, which emit no logs.
    pub tx_selector: String,
    /// Market id decoded from reverted Morpho liquidate calldata, when present.
    pub reverted_market_id: Option<String>,
    /// Market-attributed lending legs (JSON column), including legs inside a
    /// `Batch` transaction.
    pub batch_legs: Vec<paralens::morpho::LendingLeg>,
}

/// One Morpho action as carried by the CSV (index-aligned columns).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxMorphoAction {
    /// bytes32 market id, lowercase 0x hex.
    pub market_id: String,
    pub action: paralens::morpho::MorphoAction,
    /// Position owner ("-" absent → None).
    pub on_behalf: Option<String>,
    /// Borrower (liquidations) or receiver (withdraw/borrow style).
    pub counterparty: Option<String>,
}

/// Zip the four aligned morpho columns into typed actions. Rows whose action
/// string doesn't parse are skipped (never guessed).
fn parse_morpho_actions(
    ids: &str,
    actions: &str,
    on_behalf: &str,
    counterparties: &str,
) -> Vec<TxMorphoAction> {
    let ids = split_pipe(ids);
    let actions = split_pipe(actions);
    let on_behalf = split_pipe(on_behalf);
    let counterparties = split_pipe(counterparties);
    let opt = |v: &[String], i: usize| -> Option<String> {
        v.get(i)
            .filter(|s| *s != "-")
            .map(|s| s.to_ascii_lowercase())
    };
    ids.iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let action = paralens::morpho::MorphoAction::parse(actions.get(i)?)?;
            Some(TxMorphoAction {
                market_id: id.to_ascii_lowercase(),
                action,
                on_behalf: opt(&on_behalf, i),
                counterparty: opt(&counterparties, i),
            })
        })
        .collect()
}

/// Parse a display-USD cell ("$1,234.56", "-$50", "—", "") into a number.
fn parse_usd(cell: &str) -> Option<f64> {
    let t = cell.trim();
    if t.is_empty() || t == "—" || t == "-" {
        return None;
    }
    let cleaned: String = t.chars().filter(|c| *c != '$' && *c != ',').collect();
    cleaned.parse().ok()
}

/// Split a pipe-separated multi-value cell into non-empty, trimmed parts.
fn split_pipe(cell: &str) -> Vec<String> {
    cell.split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Load classified protocol transactions from a `fetch_wallet` `wallet_report.csv`.
/// Column access is by header name, so it is robust to column reordering and to
/// the many columns this layer does not need.
pub fn load_protocol_txs_from_csv(path: &Path) -> Result<Vec<ProtocolTx>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path)
        .with_context(|| format!("open {}", path.display()))?;
    let headers = reader.headers().context("read CSV header")?.clone();
    let index: HashMap<&str, usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| (h, i))
        .collect();

    let mut out = Vec::new();
    for record in reader.records() {
        let record = record.context("read CSV record")?;
        let get = |name: &str| -> &str {
            index
                .get(name)
                .and_then(|i| record.get(*i))
                .unwrap_or("")
                .trim()
        };
        out.push(ProtocolTx {
            tx_hash: get("tx_hash").to_string(),
            block: get("block").parse().unwrap_or(0),
            date: get("date").to_string(),
            signer: get("signer").to_ascii_lowercase(),
            actor: get("actor").to_ascii_lowercase(),
            intent: get("category").to_string(),
            intent_label: get("subcategory").to_string(),
            reverted: matches!(get("reverted"), "true" | "1"),
            net_usd: parse_usd(get("net_usd")),
            realized_pnl_usd: parse_usd(get("realized_pnl_usd")),
            tx_to: get("tx_to").to_ascii_lowercase(),
            scoped_address: get("wallet_address").to_ascii_lowercase(),
            protocols: split_pipe(get("protocols")),
            contracts_called: split_pipe(&get("contracts_called").to_ascii_lowercase()),
            tokens_in: split_pipe(get("token_in_syms")),
            tokens_out: split_pipe(get("token_out_syms")),
            behavioral_tags: split_pipe(get("behavioral_tags")),
            morpho_actions: parse_morpho_actions(
                get("morpho_market_ids"),
                get("morpho_actions"),
                get("morpho_on_behalf"),
                get("morpho_counterparties"),
            ),
            tx_selector: get("tx_selector").to_ascii_lowercase(),
            reverted_market_id: {
                let v = get("reverted_market_id").to_ascii_lowercase();
                (!v.is_empty() && v != "-").then_some(v)
            },
            batch_legs: serde_json::from_str(get("batch_legs")).unwrap_or_default(),
        });
    }
    Ok(out)
}

impl ProtocolTx {
    /// Whether this transaction touches `def`'s contract set — via the scoped
    /// address (when the report was fetched on the protocol contract), the
    /// top-level target, or any called contract.
    #[must_use]
    pub fn touches(&self, def: &crate::ProtocolDefinition) -> bool {
        def.contains(&self.scoped_address)
            || def.contains(&self.tx_to)
            || self.contracts_called.iter().any(|c| def.contains(c))
    }
}
