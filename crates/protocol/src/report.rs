//! `ProtocolIntelReport` — the delivered protocol-intelligence artifact: usage &
//! flow intelligence plus the smart-money leaderboard, over one protocol's
//! activity. Serializes to the `protocol_intel.json` a team consumes.

use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::smart_money::{build_smart_money, SmartMoneyEntry};
use crate::usage::{build_usage, ProtocolUsage};
use crate::ProtocolDefinition;

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolMeta {
    pub id: String,
    pub name: String,
    pub chain_id: u64,
    pub contract_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolIntelReport {
    pub protocol: ProtocolMeta,
    /// How many of the input transactions were attributed to this protocol.
    pub observed_txs: usize,
    pub usage: ProtocolUsage,
    pub smart_money: Vec<SmartMoneyEntry>,
}

impl ProtocolIntelReport {
    /// Build the report: filter the input to transactions touching the protocol,
    /// then compute usage (Feature 2) and the smart-money ranking (Feature 1).
    #[must_use]
    pub fn build(def: &ProtocolDefinition, all_txs: &[ProtocolTx], top_wallets: usize) -> Self {
        let scoped: Vec<ProtocolTx> =
            all_txs.iter().filter(|t| t.touches(def)).cloned().collect();
        let usage = build_usage(&scoped);
        let smart_money = build_smart_money(&scoped, def, top_wallets);
        Self {
            protocol: ProtocolMeta {
                id: def.id.as_str().to_string(),
                name: def.name.clone(),
                chain_id: def.chain_id,
                contract_count: def.contracts.len(),
            },
            observed_txs: scoped.len(),
            usage,
            smart_money,
        }
    }

    /// Pretty JSON for `protocol_intel.json`.
    pub fn to_json(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}
