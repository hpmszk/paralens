//! Aggregate unknown contract hits across a wallet run for registry growth.

use std::collections::BTreeMap;

use crate::presentation::intel_row::WalletClassifyRowV4;

/// One contract address observed in a wallet run without registry coverage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryCandidate {
    pub address: String,
    pub hit_count: usize,
    pub wallet: String,
    pub tx_hashes: Vec<String>,
}

/// Accumulator for unknown contracts across classified rows.
#[derive(Debug, Default)]
pub struct RegistryCandidateAccumulator {
    wallet: String,
    by_address: BTreeMap<String, RegistryCandidate>,
}

impl RegistryCandidateAccumulator {
    #[must_use]
    pub fn new(wallet: impl Into<String>) -> Self {
        Self {
            wallet: wallet.into(),
            by_address: BTreeMap::new(),
        }
    }

    pub fn record_row(&mut self, row: &WalletClassifyRowV4) {
        if row.unknown_contracts.is_empty() {
            return;
        }
        for addr in row.unknown_contracts.split('|') {
            let addr = addr.trim();
            if addr.is_empty() {
                continue;
            }
            let entry =
                self.by_address
                    .entry(addr.to_string())
                    .or_insert_with(|| RegistryCandidate {
                        address: addr.to_string(),
                        hit_count: 0,
                        wallet: self.wallet.clone(),
                        tx_hashes: Vec::new(),
                    });
            entry.hit_count += 1;
            if entry.tx_hashes.len() < 5 && !entry.tx_hashes.contains(&row.hash) {
                entry.tx_hashes.push(row.hash.clone());
            }
        }
    }

    #[must_use]
    pub fn candidates(&self) -> Vec<RegistryCandidate> {
        let mut out: Vec<_> = self.by_address.values().cloned().collect();
        out.sort_by(|a, b| {
            b.hit_count
                .cmp(&a.hit_count)
                .then_with(|| a.address.cmp(&b.address))
        });
        out
    }

    /// Render YAML suitable for human review before merging into `ethereum_v1.yaml`.
    #[must_use]
    pub fn render_yaml(&self) -> String {
        let candidates = self.candidates();
        if candidates.is_empty() {
            return "# No unknown contracts observed in this wallet run.\n".to_string();
        }

        let mut out = String::from(
            "# Auto-generated registry candidates — human review required before merge.\n",
        );
        out.push_str("# Do not auto-merge; registry is classification authority.\n\n");
        out.push_str("candidates:\n");
        for c in candidates {
            out.push_str(&format!("  - address: \"{}\"\n", c.address));
            out.push_str(&format!("    hit_count: {}\n", c.hit_count));
            out.push_str(&format!("    wallet: \"{}\"\n", c.wallet));
            out.push_str("    inferred_role: null\n");
            out.push_str("    inferred_protocol: null\n");
            if !c.tx_hashes.is_empty() {
                out.push_str("    sample_tx_hashes:\n");
                for hash in &c.tx_hashes {
                    out.push_str(&format!("      - \"{}\"\n", hash));
                }
            }
            out.push_str(&format!("    rank_score: {}\n", c.hit_count));
        }
        out
    }
}

/// Write `registry_candidates.yaml` beside the wallet report when candidates exist.
pub fn write_registry_candidates(
    dir: &std::path::Path,
    accumulator: &RegistryCandidateAccumulator,
) -> std::io::Result<Option<std::path::PathBuf>> {
    let yaml = accumulator.render_yaml();
    if accumulator.candidates().is_empty() {
        return Ok(None);
    }
    let path = dir.join("registry_candidates.yaml");
    std::fs::write(&path, yaml)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paralens_txn::presentation::economic::DisplayMoney;

    fn minimal_row(unknown: &str, hash: &str) -> WalletClassifyRowV4 {
        WalletClassifyRowV4 {
            schema_version: 4,
            hash: hash.to_string(),
            intent: String::new(),
            intent_label: String::new(),
            intent_status: String::new(),
            intent_confidence: String::new(),
            signer: String::new(),
            actor: String::new(),
            block_number: 0,
            block_timestamp: 0,
            date: String::new(),
            reverted: false,
            token_in: String::new(),
            token_out: String::new(),
            fee_usd: DisplayMoney::zero(),
            received_usd: DisplayMoney::zero(),
            net_tx_usd: DisplayMoney::zero(),
            priced: String::new(),
            flags: Vec::new(),
            motifs: String::new(),
            fragments: String::new(),
            gas_native: String::new(),
            etherscan_url: String::new(),
            unpriced_assets: Vec::new(),
            warnings: Vec::new(),
            refusals: Vec::new(),
            legacy_pnl_usd: None,
            tx_to: String::new(),
            tx_value_wei: String::new(),
            execution_outcome: String::new(),
            intent_actor_matches_signer: true,
            matched_rule: String::new(),
            motif_details: String::new(),
            behavioral_tags: String::new(),
            primary_motif_ids: String::new(),
            net_usd_before_gas: DisplayMoney::zero(),
            structural_profit_usd: DisplayMoney::zero(),
            structural_profit_native: String::new(),
            realized_pnl_native: String::new(),
            realized_pnl_usd: DisplayMoney::zero(),
            realized_pnl_basis: String::new(),
            price_snapshot_id: String::new(),
            review_reasons: String::new(),
            protocols: String::new(),
            routers: String::new(),
            contracts_called: String::new(),
            semantic_scopes: String::new(),
            token_in_addrs: String::new(),
            token_in_syms: String::new(),
            token_in_amts: String::new(),
            token_out_addrs: String::new(),
            token_out_syms: String::new(),
            token_out_amts: String::new(),
            unique_tokens_count: String::new(),
            unique_contracts_count: String::new(),
            frame_count: String::new(),
            max_call_depth: String::new(),
            economic_movements: String::new(),
            tvfg_edges: String::new(),
            registry_coverage_pct: String::new(),
            unknown_contracts: unknown.to_string(),
            registry_snapshot_id: String::new(),
            flash_loan_provider: String::new(),
            bridge_contract: String::new(),
            gas_used: String::new(),
            priority_fee_per_gas: String::new(),
            has_flash_loan_motif: String::new(),
            has_cyclic_arbitrage: String::new(),
            has_cross_pool_convergence: String::new(),
            has_closed_value_flow: String::new(),
            asset_relations: String::new(),
            contracts_created: String::new(),
            internal_eth_transfer_count: String::new(),
            non_economic_movements: String::new(),
            tvfg_nodes: String::new(),
            protocol_fees_native: String::new(),
            flash_loan_fees_native: String::new(),
            structural_motifs_without_registry: String::new(),
            registry_conflicts_count: String::new(),
            nft_assets: String::new(),
            v4_pools: String::new(),
            structural_proof: String::new(),
            secondary_motif_ids: String::new(),
            fragment_details: String::new(),
            wallet_address: "0xabc".to_string(),
            tx_index: "0".to_string(),
            morpho_market_ids: String::new(),
            morpho_actions: String::new(),
            morpho_on_behalf: String::new(),
            morpho_counterparties: String::new(),
            tx_selector: String::new(),
            reverted_market_id: String::new(),
            batch_legs: String::new(),
        }
    }

    #[test]
    fn accumulator_dedupes_and_counts() {
        let mut acc = RegistryCandidateAccumulator::new("0xwallet");
        acc.record_row(&minimal_row("0xdead|0xbeef", "0xtx1"));
        acc.record_row(&minimal_row("0xdead", "0xtx2"));
        let c = acc.candidates();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].address, "0xdead");
        assert_eq!(c[0].hit_count, 2);
    }
}
