//! Morpho Blue typed projection: actions, markets, and lending legs.
//!
//! Morpho Blue is a singleton (`0xBBBB…EEFFCb`); every market lives inside it,
//! keyed by a `bytes32` market id carried as `topic1` on all seven core events.
//! This module turns those raw logs into typed, market-attributed facts:
//!
//! * [`MorphoActionRef`] — one decoded Morpho event (action, market id, parties,
//!   raw amounts), extracted purely from `AttributedLog`s. Attached to
//!   `TransactionAnalysis` so every downstream consumer sees *which market* a
//!   transaction touched, not just that it touched Morpho.
//! * [`MarketRegistry`] — the `market_id → MarketParams` index built from
//!   `CreateMarket` logs (offline) and/or cached on-chain reads, with human
//!   label resolution (`wstETH/USDC · 86%`). Every label carries a confidence —
//!   a raw id is never silently presented as resolved.
//! * [`lending_legs`] — the join of L4 lending motifs to Morpho actions, which
//!   makes actions *inside `Batch` transactions* countable (the "liquidation
//!   hidden in a batch shows as 0%" fix) and, when market params are known,
//!   USD-values each leg with the transaction's own price snapshot.
//!
//! Everything here is deterministic and offline: topic0 constants are keccak
//! hashes of the canonical `IMorpho` signatures (same values as the registry
//! YAML), and decoding reads only topics/data words.

use std::collections::BTreeMap;
use std::path::Path;

use alloy_primitives::{Address, B256, U256};
use serde::{Deserialize, Serialize};

use crate::economic_valuation::amount_quote_value;
use crate::l2_ledger::asset_lane_id;
use crate::l4_meaning::motif::{Motif, MotifKind};
use crate::l6_economic::policy::{FixedPointAmount, PriceSnapshot};
use crate::reconstruction::attribution::types::AttributedLog;
use crate::reconstruction::movements::hash::keccak256 as keccak_hash;
use crate::reconstruction::trace_rpc::normalize::NormalizedCallFrame;
use crate::reconstruction::AssetId;

/// The Morpho Blue singleton on Ethereum mainnet.
pub const MORPHO_BLUE_ADDRESS: &str = "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb";
/// Morpho Blue `liquidate(MarketParams,address,uint256,uint256,bytes)`.
pub const LIQUIDATE_SELECTOR: [u8; 4] = [0xd8, 0xea, 0xbc, 0xb8];

// topic0 constants — keccak256 of the canonical IMorpho event signatures.
// Identical to the values in registry/ethereum_v1.yaml; duplicated as typed
// constants so this decoder is self-contained and compile-time checked.
const SUPPLY: &str = "0xedf8870433c83823eb071d3df1caa8d008f12f6440918c20d75a3602cda30fe0";
const WITHDRAW: &str = "0xa56fc0ad5702ec05ce63666221f796fb62437c32db1aa1aa075fc6484cf58fbf";
const BORROW: &str = "0x570954540bed6b1304a87dfe815a5eda4a648f7097a16240dcd85c9b5fd42a43";
const REPAY: &str = "0x52acb05cebbd3cd39715469f22afbf5a17496295ef3bc9bb5944056c63ccaa09";
const SUPPLY_COLLATERAL: &str =
    "0xa3b9472a1399e17e123f3c2e6586c23e504184d504de59cdaa2b375e880c6184";
const WITHDRAW_COLLATERAL: &str =
    "0xe80ebd7cc9223d7382aab2e0d1d6155c65651f83d53c8b9b06901d167e321142";
const LIQUIDATE: &str = "0xa4946ede45d0c6f06a0f5ce92c9ad3b4751452d2fe0e25010783bcab57a67e41";
/// `CreateMarket(bytes32,(address,address,address,address,uint256))`.
const CREATE_MARKET: &str = "0xac4b2400f169220b0c0afdde7a0b32e775ba727ea1cb30b35f935cdaab8683ac";
/// `CreateMarket` topic0, exposed for log-scan queries (registry generators).
pub const CREATE_MARKET_TOPIC0: &str = CREATE_MARKET;

fn topic(hex: &str) -> B256 {
    hex.parse().expect("valid topic0 constant")
}

fn morpho_blue() -> Address {
    MORPHO_BLUE_ADDRESS
        .parse()
        .expect("valid singleton address")
}

/// The seven Morpho Blue core actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MorphoAction {
    Supply,
    Withdraw,
    Borrow,
    Repay,
    SupplyCollateral,
    WithdrawCollateral,
    Liquidate,
}

impl MorphoAction {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            MorphoAction::Supply => "Supply",
            MorphoAction::Withdraw => "Withdraw",
            MorphoAction::Borrow => "Borrow",
            MorphoAction::Repay => "Repay",
            MorphoAction::SupplyCollateral => "SupplyCollateral",
            MorphoAction::WithdrawCollateral => "WithdrawCollateral",
            MorphoAction::Liquidate => "Liquidate",
        }
    }

    /// Parse the `as_str` form back (CSV round-trip).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "Supply" => MorphoAction::Supply,
            "Withdraw" => MorphoAction::Withdraw,
            "Borrow" => MorphoAction::Borrow,
            "Repay" => MorphoAction::Repay,
            "SupplyCollateral" => MorphoAction::SupplyCollateral,
            "WithdrawCollateral" => MorphoAction::WithdrawCollateral,
            "Liquidate" => MorphoAction::Liquidate,
            _ => return None,
        })
    }

    /// Whether the moved asset is the market's loan token (vs collateral token).
    /// For `Liquidate`, the *repaid* amount is loan-token; the seized amount is
    /// collateral and carried separately.
    #[must_use]
    pub fn moves_loan_token(self) -> bool {
        !matches!(
            self,
            MorphoAction::SupplyCollateral | MorphoAction::WithdrawCollateral
        )
    }
}

/// One decoded Morpho Blue event: which market, what action, who, how much.
/// Raw (token-native) amounts; USD attribution happens in [`lending_legs`]
/// where the market params and the tx price snapshot are both available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MorphoActionRef {
    pub log_index: u32,
    pub action: MorphoAction,
    pub market_id: B256,
    /// The transaction-level caller of the singleton (indexed or data word 0,
    /// depending on the event).
    pub caller: Option<Address>,
    /// The position owner the action applies to (supplier / borrower).
    pub on_behalf: Option<Address>,
    /// Payout target for withdraw/borrow-style actions.
    pub receiver: Option<Address>,
    /// The liquidated borrower (`Liquidate` only; `on_behalf` is unset there).
    pub borrower: Option<Address>,
    /// Primary asset amount: assets for supply/withdraw/borrow/repay/collateral
    /// actions; *repaid* assets for `Liquidate`.
    pub assets: U256,
    /// Collateral seized (`Liquidate` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seized_assets: Option<U256>,
    /// Bad debt realized by the market (`Liquidate` only) — socialized to
    /// suppliers, so a nonzero value here is a first-class risk signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_debt_assets: Option<U256>,
}

/// A reverted Morpho Blue liquidate call decoded from calldata. Reverted calls
/// emit no logs, so this is the only way the protocol layer can attach failed
/// clearing attempts to a specific market.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertedLiquidationCall {
    pub market_id: B256,
    pub borrower: Address,
}

fn topic_addr(log: &AttributedLog, index: usize) -> Option<Address> {
    log.topics
        .get(index)
        .map(|t| Address::from_slice(&t.as_slice()[12..]))
}

fn data_word(log: &AttributedLog, index: usize) -> Option<U256> {
    let start = index.checked_mul(32)?;
    let end = start.checked_add(32)?;
    log.data.get(start..end).map(|w| U256::from_be_slice(w))
}

fn data_word_addr(log: &AttributedLog, index: usize) -> Option<Address> {
    let start = index.checked_mul(32)?;
    let word = log.data.get(start..start + 32)?;
    Some(Address::from_slice(&word[12..32]))
}

/// Decode one Morpho Blue log into a typed action. Returns `None` for logs that
/// are not Morpho core events or not emitted by the singleton.
///
/// Data layouts follow the canonical `IMorpho` definitions — which parameters
/// are indexed differs per event, so the word offsets below are load-bearing:
/// * `Supply(id ix, caller ix, onBehalf ix, assets, shares)` → assets = w0
/// * `Withdraw(id ix, caller, onBehalf ix, receiver ix, assets, shares)` → caller = w0, assets = w1
/// * `Borrow` — same shape as `Withdraw`
/// * `Repay(id ix, caller ix, onBehalf ix, assets, shares)` → assets = w0
/// * `SupplyCollateral(id ix, caller ix, onBehalf ix, assets)` → assets = w0
/// * `WithdrawCollateral(id ix, caller, onBehalf ix, receiver ix, assets)` → caller = w0, assets = w1
/// * `Liquidate(id ix, caller ix, borrower ix, repaid, repaidShares, seized, badDebt, badDebtShares)`
///   → repaid = w0, seized = w2, badDebt = w3
#[must_use]
pub fn decode_morpho_log(log: &AttributedLog) -> Option<MorphoActionRef> {
    if log.address != morpho_blue() {
        return None;
    }
    let topic0 = *log.topics.first()?;
    let market_id = *log.topics.get(1)?;
    let make = |action: MorphoAction| MorphoActionRef {
        log_index: log.log_index,
        action,
        market_id,
        caller: None,
        on_behalf: None,
        receiver: None,
        borrower: None,
        assets: U256::ZERO,
        seized_assets: None,
        bad_debt_assets: None,
    };

    let action = if topic0 == topic(SUPPLY) {
        let mut a = make(MorphoAction::Supply);
        a.caller = topic_addr(log, 2);
        a.on_behalf = topic_addr(log, 3);
        a.assets = data_word(log, 0)?;
        a
    } else if topic0 == topic(WITHDRAW) {
        let mut a = make(MorphoAction::Withdraw);
        a.caller = data_word_addr(log, 0);
        a.on_behalf = topic_addr(log, 2);
        a.receiver = topic_addr(log, 3);
        a.assets = data_word(log, 1)?;
        a
    } else if topic0 == topic(BORROW) {
        let mut a = make(MorphoAction::Borrow);
        a.caller = data_word_addr(log, 0);
        a.on_behalf = topic_addr(log, 2);
        a.receiver = topic_addr(log, 3);
        a.assets = data_word(log, 1)?;
        a
    } else if topic0 == topic(REPAY) {
        let mut a = make(MorphoAction::Repay);
        a.caller = topic_addr(log, 2);
        a.on_behalf = topic_addr(log, 3);
        a.assets = data_word(log, 0)?;
        a
    } else if topic0 == topic(SUPPLY_COLLATERAL) {
        let mut a = make(MorphoAction::SupplyCollateral);
        a.caller = topic_addr(log, 2);
        a.on_behalf = topic_addr(log, 3);
        a.assets = data_word(log, 0)?;
        a
    } else if topic0 == topic(WITHDRAW_COLLATERAL) {
        let mut a = make(MorphoAction::WithdrawCollateral);
        a.caller = data_word_addr(log, 0);
        a.on_behalf = topic_addr(log, 2);
        a.receiver = topic_addr(log, 3);
        a.assets = data_word(log, 1)?;
        a
    } else if topic0 == topic(LIQUIDATE) {
        let mut a = make(MorphoAction::Liquidate);
        a.caller = topic_addr(log, 2);
        a.borrower = topic_addr(log, 3);
        a.assets = data_word(log, 0)?; // repaid assets (loan token)
        a.seized_assets = data_word(log, 2);
        a.bad_debt_assets = data_word(log, 3);
        a
    } else {
        return None;
    };
    Some(action)
}

/// Extract every Morpho action from a transaction's logs, in log order.
#[must_use]
pub fn extract_morpho_actions(logs: &[AttributedLog]) -> Vec<MorphoActionRef> {
    let mut actions: Vec<MorphoActionRef> = logs.iter().filter_map(decode_morpho_log).collect();
    actions.sort_by_key(|a| a.log_index);
    actions
}

/// Decode the first reverted Morpho Blue liquidation call in a normalized call
/// tree. The transaction-level caller may be a router, so the scanner accepts
/// any frame whose callee is the singleton and selector is `liquidate`.
#[must_use]
pub fn decode_reverted_liquidation_call(
    root: &NormalizedCallFrame,
) -> Option<RevertedLiquidationCall> {
    fn scan(frame: &NormalizedCallFrame) -> Option<RevertedLiquidationCall> {
        let is_morpho = frame
            .to
            .is_some_and(|to| format!("{to:#x}") == MORPHO_BLUE_ADDRESS);
        if is_morpho && frame.sighash == Some(LIQUIDATE_SELECTOR) {
            if let Some(input) = frame.input.as_deref() {
                if let Some(decoded) = decode_liquidate_input(input) {
                    return Some(decoded);
                }
            }
        }
        frame.calls.iter().find_map(scan)
    }

    scan(root)
}

fn decode_liquidate_input(input: &[u8]) -> Option<RevertedLiquidationCall> {
    if input.len() < 4 + 8 * 32 || input.get(..4)? != LIQUIDATE_SELECTOR {
        return None;
    }
    let args = &input[4..];
    // MarketParams is a static tuple, encoded inline as five ABI words:
    // loanToken, collateralToken, oracle, irm, lltv. The market id is
    // keccak256(abi.encode(MarketParams)).
    let params = args.get(..5 * 32)?;
    let borrower_word = args.get(5 * 32..6 * 32)?;
    let borrower = Address::from_slice(&borrower_word[12..32]);
    Some(RevertedLiquidationCall {
        market_id: B256::from(keccak_hash(params)),
        borrower,
    })
}

// ── Market registry: market_id → params + label ─────────────────────────────

/// A Morpho Blue market's immutable parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketParams {
    pub loan_token: Address,
    pub collateral_token: Address,
    pub oracle: Address,
    pub irm: Address,
    /// WAD-scaled liquidation LTV (1e18 = 100%).
    pub lltv: U256,
}

impl MarketParams {
    /// LLTV as a percentage (e.g. 86.0).
    #[must_use]
    pub fn lltv_pct(&self) -> f64 {
        // lltv / 1e16 = percent; safe in f64 for display purposes.
        let scaled = self.lltv / U256::from(10u64).pow(U256::from(12u64));
        scaled.to::<u128>() as f64 / 10_000.0
    }
}

/// How a market label was resolved. A raw id is never shown as if resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelConfidence {
    Resolved,
    Unresolved,
}

/// The `market_id → MarketParams` index. Built offline from `CreateMarket` logs
/// in the fetched window, optionally merged with a cached on-chain
/// `idToMarketParams` dump (`market_registry.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketRegistry {
    pub markets: BTreeMap<B256, MarketParams>,
    /// Cached `token address → symbol` resolutions for loan/collateral tokens,
    /// persisted so label rendering stays offline after one generator run. An
    /// absent entry means unresolved — a symbol is never guessed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tokens: BTreeMap<Address, String>,
}

impl MarketRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Decode a `CreateMarket` log (`topic1` = id; data = the five MarketParams
    /// words) and index it. Returns `true` if the log was a CreateMarket.
    pub fn ingest_create_market(&mut self, log: &AttributedLog) -> bool {
        if log.address != morpho_blue() || log.topics.first() != Some(&topic(CREATE_MARKET)) {
            return false;
        }
        let Some(id) = log.topics.get(1).copied() else {
            return false;
        };
        let (Some(loan), Some(collateral), Some(oracle), Some(irm), Some(lltv)) = (
            data_word_addr(log, 0),
            data_word_addr(log, 1),
            data_word_addr(log, 2),
            data_word_addr(log, 3),
            data_word(log, 4),
        ) else {
            return false;
        };
        self.markets.insert(
            id,
            MarketParams {
                loan_token: loan,
                collateral_token: collateral,
                oracle,
                irm,
                lltv,
            },
        );
        true
    }

    /// Scan a transaction's logs for `CreateMarket` events.
    pub fn ingest_logs(&mut self, logs: &[AttributedLog]) {
        for log in logs {
            self.ingest_create_market(log);
        }
    }

    #[must_use]
    pub fn params(&self, id: &B256) -> Option<&MarketParams> {
        self.markets.get(id)
    }

    /// Cached symbol for a token address, if a generator resolved one.
    #[must_use]
    pub fn symbol_of(&self, address: Address) -> Option<String> {
        self.tokens.get(&address).cloned()
    }

    /// Distinct loan/collateral token addresses that have no cached symbol yet
    /// — the work list for a registry generator's `symbol()` resolution pass.
    #[must_use]
    pub fn unresolved_tokens(&self) -> Vec<Address> {
        let mut set = std::collections::BTreeSet::new();
        for p in self.markets.values() {
            set.insert(p.loan_token);
            set.insert(p.collateral_token);
        }
        set.into_iter()
            .filter(|a| !self.tokens.contains_key(a))
            .collect()
    }

    /// Human label for a market: `"wstETH/USDC · 86%"` when params + symbols
    /// resolve, else the truncated raw id with `Unresolved` confidence.
    pub fn label(
        &self,
        id: &B256,
        symbol_of: &dyn Fn(Address) -> Option<String>,
    ) -> (String, LabelConfidence) {
        if let Some(p) = self.markets.get(id) {
            if let (Some(coll), Some(loan)) =
                (symbol_of(p.collateral_token), symbol_of(p.loan_token))
            {
                return (
                    format!("{coll}/{loan} · {:.0}%", p.lltv_pct()),
                    LabelConfidence::Resolved,
                );
            }
        }
        let hex = format!("{id:#x}");
        (
            format!("{}…{}", &hex[..10], &hex[hex.len() - 4..]),
            LabelConfidence::Unresolved,
        )
    }

    pub fn load_json(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save_json(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    /// Merge another registry (e.g. an on-chain dump) into this one.
    pub fn merge(&mut self, other: MarketRegistry) {
        self.markets.extend(other.markets);
        self.tokens.extend(other.tokens);
    }
}

// ── Vault registry: MetaMorpho vaults discovered from factory events ────────

/// MetaMorpho factory addresses on Ethereum mainnet. Every MetaMorpho vault is
/// announced by exactly one `CreateMetaMorpho` log on one of these, so a
/// factory log scan gives full vault coverage — the hand-curated registry
/// entries are a display-name overlay on top, never the coverage source.
pub const METAMORPHO_FACTORY_ADDRESSES: [&str; 2] = [
    // v1.0 ("Old MetaMorpho Factory")
    "0xa9c3d3a366466fa809d1ae982fb2c46e5fc41101",
    // v1.1
    "0x1897a8997241c1cd4bd0698647e4eb7213535c24",
];

#[must_use]
pub fn metamorpho_factories() -> [Address; 2] {
    METAMORPHO_FACTORY_ADDRESSES.map(|a| a.parse().expect("valid factory address"))
}

/// `CreateMetaMorpho` topic0, derived from the canonical signature so the
/// constant can never drift from the decoder below.
#[must_use]
pub fn create_metamorpho_topic0() -> B256 {
    B256::from(keccak_hash(
        b"CreateMetaMorpho(address,address,address,uint256,address,string,string,bytes32)",
    ))
}

/// One discovered MetaMorpho vault, as announced by its factory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultInfo {
    /// The vault's underlying ERC-4626 asset.
    pub asset: Address,
    /// On-chain vault name from the factory event; absent means the event's
    /// string failed to decode — never guessed.
    pub name: Option<String>,
    pub symbol: Option<String>,
    /// The factory that announced the vault (distinguishes v1.0 from v1.1).
    pub factory: Address,
}

/// The `vault address → VaultInfo` index, built from `CreateMetaMorpho` factory
/// logs. Persisted as `vault_registry.json` next to `market_registry.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VaultRegistry {
    pub vaults: BTreeMap<Address, VaultInfo>,
}

impl VaultRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Decode a `CreateMetaMorpho` log (`topic1` = vault, `topic3` = asset;
    /// data = [initialOwner, initialTimelock, name, symbol, salt]) and index
    /// it. Returns `true` if the log was a CreateMetaMorpho from a known
    /// factory.
    pub fn ingest_create_metamorpho(&mut self, log: &AttributedLog) -> bool {
        if log.topics.first() != Some(&create_metamorpho_topic0())
            || !metamorpho_factories().contains(&log.address)
        {
            return false;
        }
        let (Some(vault), Some(asset)) = (topic_addr(log, 1), topic_addr(log, 3)) else {
            return false;
        };
        self.vaults.insert(
            vault,
            VaultInfo {
                asset,
                name: data_dynamic_string(log, 2),
                symbol: data_dynamic_string(log, 3),
                factory: log.address,
            },
        );
        true
    }

    /// Scan a batch of logs for `CreateMetaMorpho` events.
    pub fn ingest_logs(&mut self, logs: &[AttributedLog]) {
        for log in logs {
            self.ingest_create_metamorpho(log);
        }
    }

    #[must_use]
    pub fn info(&self, vault: &Address) -> Option<&VaultInfo> {
        self.vaults.get(vault)
    }

    /// Display label: `"Steakhouse USDC (steakUSDC)"`, degrading to whichever
    /// of name/symbol decoded. `None` when neither did — callers fall back to
    /// the address, never a guess.
    #[must_use]
    pub fn label(&self, vault: &Address) -> Option<String> {
        let info = self.vaults.get(vault)?;
        match (&info.name, &info.symbol) {
            (Some(name), Some(symbol)) => Some(format!("{name} ({symbol})")),
            (Some(name), None) => Some(name.clone()),
            (None, Some(symbol)) => Some(symbol.clone()),
            (None, None) => None,
        }
    }

    pub fn load_json(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save_json(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    /// Merge another registry into this one (idempotent generator reruns).
    pub fn merge(&mut self, other: VaultRegistry) {
        self.vaults.extend(other.vaults);
    }
}

/// Decode an ABI dynamic string from log data, given the index of the word
/// holding its offset. Rejects empty/oversized/non-UTF-8 so a bad decode never
/// becomes a display name.
fn data_dynamic_string(log: &AttributedLog, offset_word_index: usize) -> Option<String> {
    let offset = usize::try_from(data_word(log, offset_word_index)?).ok()?;
    let len_word = log.data.get(offset..offset + 32)?;
    let len = usize::try_from(u64::from_be_bytes(len_word[24..32].try_into().ok()?)).ok()?;
    let bytes = log.data.get(offset + 32..offset + 32 + len)?;
    let text = String::from_utf8(bytes.to_vec()).ok()?;
    let text = text.trim();
    if text.is_empty() || text.len() > 100 {
        return None;
    }
    Some(text.to_string())
}

// ── Lending legs: L4 motifs joined to Morpho actions ────────────────────────

/// One lending action inside a transaction, market-attributed and (when the
/// market's token is known) USD-valued. A simple tx has one leg; a `Batch` tx
/// has one per embedded lending motif — which is what makes batch-embedded
/// liquidations countable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LendingLeg {
    /// The L4 motif kind, e.g. "LendingDeposit", "Liquidate".
    pub motif_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<MorphoAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market_id: Option<B256>,
    /// Raw primary amount (token-native), from the Morpho event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<U256>,
    /// USD value of the primary amount, priced with the tx's own snapshot when
    /// the market's token is known via the [`MarketRegistry`]. Never guessed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd: Option<FixedPointAmount>,
    /// Seized collateral USD for liquidation legs, when priceable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seized_usd: Option<FixedPointAmount>,
    /// Bad debt realized by the market on liquidation, in loan-token units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_debt: Option<U256>,
    /// Bad debt valued in USD when the market's loan token is resolvable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_debt_usd: Option<FixedPointAmount>,
}

fn lending_motif(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::LendingDeposit
            | MotifKind::LendingWithdraw
            | MotifKind::Borrow
            | MotifKind::Repay
            | MotifKind::Liquidate
    )
}

/// Join lending motifs to Morpho actions by log index and value each leg.
///
/// Pure over its inputs: motifs (L4), decoded actions, the tx price snapshot,
/// and an optional market registry for token resolution. A leg with no matching
/// Morpho action (e.g. an Aave motif in the same tx) keeps `action: None`.
#[must_use]
pub fn lending_legs(
    motifs: &[Motif],
    actions: &[MorphoActionRef],
    price_snapshot: Option<&PriceSnapshot>,
    chain_id: u64,
    markets: Option<&MarketRegistry>,
) -> Vec<LendingLeg> {
    use crate::l1_evidence::EvidenceRef;

    let value = |token: Address, amount: U256| -> Option<FixedPointAmount> {
        amount_quote_value(
            asset_lane_id(chain_id, &AssetId::Erc20(token)),
            amount,
            price_snapshot,
        )
    };

    let mut legs = Vec::new();
    for motif in motifs {
        if !lending_motif(motif.kind) {
            continue;
        }
        let log_index = motif.evidence.iter().find_map(|e| match e {
            EvidenceRef::Log(idx) => Some(*idx),
            _ => None,
        });
        let action = log_index.and_then(|idx| actions.iter().find(|a| a.log_index == idx));

        let mut leg = LendingLeg {
            motif_kind: format!("{:?}", motif.kind),
            action: action.map(|a| a.action),
            market_id: action.map(|a| a.market_id),
            assets: action.map(|a| a.assets),
            usd: None,
            seized_usd: None,
            bad_debt: action.and_then(|a| a.bad_debt_assets),
            bad_debt_usd: None,
        };
        if let (Some(a), Some(reg)) = (action, markets) {
            if let Some(params) = reg.params(&a.market_id) {
                let primary_token = if a.action.moves_loan_token() {
                    params.loan_token
                } else {
                    params.collateral_token
                };
                leg.usd = value(primary_token, a.assets);
                if let Some(seized) = a.seized_assets {
                    leg.seized_usd = value(params.collateral_token, seized);
                }
                if let Some(bad_debt) = a.bad_debt_assets {
                    leg.bad_debt_usd = value(params.loan_token, bad_debt);
                }
            }
        }
        legs.push(leg);
    }
    legs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(b: u8) -> Address {
        Address::from([b; 20])
    }

    fn addr_topic(a: Address) -> B256 {
        let mut t = [0u8; 32];
        t[12..].copy_from_slice(a.as_slice());
        B256::from(t)
    }

    fn word(v: u64) -> [u8; 32] {
        let mut w = [0u8; 32];
        w[24..].copy_from_slice(&v.to_be_bytes());
        w
    }

    fn addr_word(a: Address) -> [u8; 32] {
        let mut w = [0u8; 32];
        w[12..].copy_from_slice(a.as_slice());
        w
    }

    fn u256_word(v: U256) -> [u8; 32] {
        v.to_be_bytes::<32>()
    }

    fn log(topic0: &str, topics_rest: Vec<B256>, data: Vec<[u8; 32]>) -> AttributedLog {
        let mut topics = vec![topic(topic0)];
        topics.extend(topics_rest);
        AttributedLog {
            log_index: 7,
            frame_index: 0,
            address: morpho_blue(),
            topics,
            data: data.concat(),
        }
    }

    const MARKET: B256 = B256::repeat_byte(0x4d);

    #[test]
    fn decodes_supply_layout() {
        // Supply: indexed id, caller, onBehalf; data [assets, shares].
        let l = log(
            SUPPLY,
            vec![MARKET, addr_topic(addr(0xca)), addr_topic(addr(0x0b))],
            vec![word(4_000_000), word(3_900_000)],
        );
        let a = decode_morpho_log(&l).expect("supply decodes");
        assert_eq!(a.action, MorphoAction::Supply);
        assert_eq!(a.market_id, MARKET);
        assert_eq!(a.caller, Some(addr(0xca)));
        assert_eq!(a.on_behalf, Some(addr(0x0b)));
        assert_eq!(a.assets, U256::from(4_000_000u64));
        assert_eq!(a.seized_assets, None);
    }

    #[test]
    fn decodes_borrow_layout_with_unindexed_caller() {
        // Borrow: indexed id, onBehalf, receiver; data [caller, assets, shares].
        let l = log(
            BORROW,
            vec![MARKET, addr_topic(addr(0x0b)), addr_topic(addr(0x5e))],
            vec![addr_word(addr(0xca)), word(1_500), word(1_499)],
        );
        let a = decode_morpho_log(&l).expect("borrow decodes");
        assert_eq!(a.action, MorphoAction::Borrow);
        assert_eq!(a.caller, Some(addr(0xca)));
        assert_eq!(a.on_behalf, Some(addr(0x0b)));
        assert_eq!(a.receiver, Some(addr(0x5e)));
        assert_eq!(a.assets, U256::from(1_500u64));
    }

    #[test]
    fn decodes_liquidate_with_seized_and_bad_debt() {
        // Liquidate: indexed id, caller, borrower; data [repaid, repaidShares,
        // seized, badDebt, badDebtShares].
        let l = log(
            LIQUIDATE,
            vec![MARKET, addr_topic(addr(0x11)), addr_topic(addr(0x22))],
            vec![word(900), word(890), word(1_000), word(5), word(4)],
        );
        let a = decode_morpho_log(&l).expect("liquidate decodes");
        assert_eq!(a.action, MorphoAction::Liquidate);
        assert_eq!(a.caller, Some(addr(0x11)), "liquidator = caller");
        assert_eq!(a.borrower, Some(addr(0x22)));
        assert_eq!(a.assets, U256::from(900u64), "repaid assets");
        assert_eq!(a.seized_assets, Some(U256::from(1_000u64)));
        assert_eq!(a.bad_debt_assets, Some(U256::from(5u64)));
    }

    #[test]
    fn ignores_foreign_emitters_and_unknown_topics() {
        // Same topic0 but emitted by a different contract — must not decode.
        let mut l = log(
            SUPPLY,
            vec![MARKET, addr_topic(addr(1)), addr_topic(addr(2))],
            vec![word(1), word(1)],
        );
        l.address = addr(0x99);
        assert!(decode_morpho_log(&l).is_none());
        // Unknown topic0 from the singleton — must not decode.
        let l2 = log(
            "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
            vec![MARKET],
            vec![word(1)],
        );
        assert!(decode_morpho_log(&l2).is_none());
    }

    #[test]
    fn decodes_reverted_liquidate_calldata_to_market() {
        let loan = addr(0xaa);
        let coll = addr(0xbb);
        let oracle = addr(0xcc);
        let irm = addr(0xdd);
        let lltv = U256::from(860_000_000_000_000_000u64);
        let borrower = addr(0xee);
        let mut input = Vec::from(LIQUIDATE_SELECTOR);
        input.extend_from_slice(&addr_word(loan));
        input.extend_from_slice(&addr_word(coll));
        input.extend_from_slice(&addr_word(oracle));
        input.extend_from_slice(&addr_word(irm));
        input.extend_from_slice(&u256_word(lltv));
        input.extend_from_slice(&addr_word(borrower));
        input.extend_from_slice(&word(10)); // seizedAssets
        input.extend_from_slice(&word(9)); // repaidShares
        input.extend_from_slice(&word(9 * 32)); // bytes offset

        let decoded = decode_liquidate_input(&input).expect("liquidate calldata decodes");
        let mut params = Vec::new();
        params.extend_from_slice(&addr_word(loan));
        params.extend_from_slice(&addr_word(coll));
        params.extend_from_slice(&addr_word(oracle));
        params.extend_from_slice(&addr_word(irm));
        params.extend_from_slice(&u256_word(lltv));
        assert_eq!(decoded.market_id, B256::from(keccak_hash(&params)));
        assert_eq!(decoded.borrower, borrower);
    }

    /// ABI-encode a dynamic string tail: length word + padded bytes.
    fn string_tail(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut len_word = [0u8; 32];
        len_word[24..].copy_from_slice(&(s.len() as u64).to_be_bytes());
        out.extend_from_slice(&len_word);
        let mut data = s.as_bytes().to_vec();
        data.resize(s.len().div_ceil(32) * 32, 0);
        out.extend_from_slice(&data);
        out
    }

    fn create_metamorpho_log(factory: Address, vault: Address, asset: Address) -> AttributedLog {
        // data: [initialOwner, initialTimelock, name_offset, symbol_offset, salt, tails…]
        let name_tail = string_tail("Steakhouse USDC");
        let name_offset = 5 * 32;
        let symbol_offset = name_offset + name_tail.len();
        let mut data = Vec::new();
        data.extend_from_slice(&addr_word(addr(0x01)));
        data.extend_from_slice(&word(86_400));
        data.extend_from_slice(&word(name_offset as u64));
        data.extend_from_slice(&word(symbol_offset as u64));
        data.extend_from_slice(&[0x5au8; 32]);
        data.extend_from_slice(&name_tail);
        data.extend_from_slice(&string_tail("steakUSDC"));
        AttributedLog {
            log_index: 3,
            frame_index: 0,
            address: factory,
            topics: vec![
                create_metamorpho_topic0(),
                addr_topic(vault),
                addr_topic(addr(0xca)),
                addr_topic(asset),
            ],
            data,
        }
    }

    #[test]
    fn vault_registry_ingests_create_metamorpho_and_labels() {
        let factory = metamorpho_factories()[1];
        let vault = addr(0x77);
        let asset = addr(0x88);
        let l = create_metamorpho_log(factory, vault, asset);

        let mut reg = VaultRegistry::new();
        assert!(reg.ingest_create_metamorpho(&l));
        let info = reg.info(&vault).expect("vault indexed");
        assert_eq!(info.asset, asset);
        assert_eq!(info.factory, factory);
        assert_eq!(info.name.as_deref(), Some("Steakhouse USDC"));
        assert_eq!(info.symbol.as_deref(), Some("steakUSDC"));
        assert_eq!(
            reg.label(&vault).as_deref(),
            Some("Steakhouse USDC (steakUSDC)")
        );

        // Same topic0 from a non-factory emitter must not index.
        let mut foreign = create_metamorpho_log(factory, addr(0x99), asset);
        foreign.address = addr(0x66);
        assert!(!reg.ingest_create_metamorpho(&foreign));
        assert!(reg.info(&addr(0x99)).is_none());
    }

    #[test]
    fn vault_registry_round_trips_json() {
        let factory = metamorpho_factories()[0];
        let mut reg = VaultRegistry::new();
        reg.ingest_create_metamorpho(&create_metamorpho_log(factory, addr(0x77), addr(0x88)));

        let dir = std::env::temp_dir().join(format!("vault_registry_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault_registry.json");
        reg.save_json(&path).unwrap();
        let loaded = VaultRegistry::load_json(&path).unwrap();
        assert_eq!(loaded.vaults, reg.vaults);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn market_registry_ingests_create_market_and_labels() {
        // CreateMarket: indexed id; data = [loan, collateral, oracle, irm, lltv].
        let loan = addr(0xaa);
        let coll = addr(0xbb);
        let lltv_86pct = U256::from(860_000_000_000_000_000u64); // 0.86e18
        let mut lltv_word = [0u8; 32];
        lltv_word.copy_from_slice(&lltv_86pct.to_be_bytes::<32>());
        let l = log(
            CREATE_MARKET,
            vec![MARKET],
            vec![
                addr_word(loan),
                addr_word(coll),
                addr_word(addr(0x03)),
                addr_word(addr(0x04)),
                lltv_word,
            ],
        );
        let mut reg = MarketRegistry::new();
        assert!(reg.ingest_create_market(&l));
        let p = reg.params(&MARKET).expect("market indexed");
        assert_eq!(p.loan_token, loan);
        assert_eq!(p.collateral_token, coll);
        assert!((p.lltv_pct() - 86.0).abs() < 0.01);

        let symbols = |a: Address| -> Option<String> {
            if a == loan {
                Some("USDC".into())
            } else if a == coll {
                Some("wstETH".into())
            } else {
                None
            }
        };
        let (label, conf) = reg.label(&MARKET, &symbols);
        assert_eq!(label, "wstETH/USDC · 86%");
        assert_eq!(conf, LabelConfidence::Resolved);

        // Unknown market → truncated id, explicitly unresolved.
        let (raw, conf) = reg.label(&B256::repeat_byte(0x01), &symbols);
        assert_eq!(conf, LabelConfidence::Unresolved);
        assert!(raw.starts_with("0x0101"));
    }

    #[test]
    fn registry_round_trips_json() {
        let mut reg = MarketRegistry::new();
        let l = log(
            CREATE_MARKET,
            vec![MARKET],
            vec![
                addr_word(addr(1)),
                addr_word(addr(2)),
                addr_word(addr(3)),
                addr_word(addr(4)),
                word(860),
            ],
        );
        reg.ingest_create_market(&l);
        reg.tokens.insert(addr(1), "USDC".into());
        let dir = std::env::temp_dir().join("paralens-market-registry-test.json");
        reg.save_json(&dir).unwrap();
        let loaded = MarketRegistry::load_json(&dir).unwrap();
        assert_eq!(loaded.markets, reg.markets);
        assert_eq!(loaded.tokens, reg.tokens);
        assert_eq!(loaded.symbol_of(addr(1)).as_deref(), Some("USDC"));
        let _ = std::fs::remove_file(dir);

        // Pre-tokens registries (no `tokens` key) still load.
        let legacy = serde_json::json!({ "markets": {} });
        let legacy: MarketRegistry = serde_json::from_value(legacy).unwrap();
        assert!(legacy.tokens.is_empty());
    }

    #[test]
    fn registry_labels_via_cached_tokens_and_lists_unresolved() {
        let loan = addr(0xaa);
        let coll = addr(0xbb);
        let l = log(
            CREATE_MARKET,
            vec![MARKET],
            vec![
                addr_word(loan),
                addr_word(coll),
                addr_word(addr(3)),
                addr_word(addr(4)),
                {
                    let mut w = [0u8; 32];
                    w.copy_from_slice(&U256::from(860_000_000_000_000_000u64).to_be_bytes::<32>());
                    w
                },
            ],
        );
        let mut reg = MarketRegistry::new();
        reg.ingest_create_market(&l);
        assert_eq!(
            reg.unresolved_tokens(),
            vec![loan.min(coll), loan.max(coll)]
        );

        reg.tokens.insert(loan, "USDC".into());
        assert_eq!(reg.unresolved_tokens(), vec![coll]);
        // Half-resolved market still labels as unresolved — never guessed.
        let symbols = |a: Address| reg.symbol_of(a);
        assert_eq!(reg.label(&MARKET, &symbols).1, LabelConfidence::Unresolved);

        reg.tokens.insert(coll, "wstETH".into());
        let symbols = |a: Address| reg.symbol_of(a);
        let (label, conf) = reg.label(&MARKET, &symbols);
        assert_eq!(label, "wstETH/USDC · 86%");
        assert_eq!(conf, LabelConfidence::Resolved);
    }

    #[test]
    fn lending_legs_join_motifs_to_actions_by_log_index() {
        use crate::l1_evidence::EvidenceRef;
        use crate::l4_meaning::motif::{MotifProvenance, MotifStatus};
        use crate::l4_meaning::ClaimConfidence;

        // A liquidate action at log 7 (as produced by `log()` above).
        let l = log(
            LIQUIDATE,
            vec![MARKET, addr_topic(addr(0x11)), addr_topic(addr(0x22))],
            vec![word(900), word(890), word(1_000), word(0), word(0)],
        );
        let actions = extract_morpho_actions(&[l]);
        assert_eq!(actions.len(), 1);

        // A Liquidate motif citing that log — as the L4 semantic layer emits it.
        let motif = Motif {
            id: 1,
            kind: MotifKind::Liquidate,
            status: MotifStatus::Proven,
            confidence: ClaimConfidence::High,
            scope_id: 0,
            actor: Some(addr(0x11)),
            counterparties: Vec::new(),
            input_edges: Vec::new(),
            output_edges: Vec::new(),
            fee_edges: Vec::new(),
            envelope_shared_edges: Vec::new(),
            residual_edges: Vec::new(),
            non_value_events: Vec::new(),
            structural_primitives: Vec::new(),
            registry_evidence: Vec::new(),
            evidence: vec![EvidenceRef::Log(7)],
            provenance: MotifProvenance {
                registry_snapshot_id: String::new(),
                detector_version: 1,
                detector_id: 0,
            },
            refusal_reasons: Vec::new(),
            mechanism: false,
        };

        let legs = lending_legs(&[motif], &actions, None, 1, None);
        assert_eq!(legs.len(), 1);
        assert_eq!(legs[0].motif_kind, "Liquidate");
        assert_eq!(legs[0].action, Some(MorphoAction::Liquidate));
        assert_eq!(legs[0].market_id, Some(MARKET));
        assert_eq!(legs[0].assets, Some(U256::from(900u64)));
        assert_eq!(legs[0].bad_debt, Some(U256::ZERO));
        // No market registry supplied → USD honestly absent, never guessed.
        assert_eq!(legs[0].usd, None);
    }
}
