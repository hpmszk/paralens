use crate::core::types::{Address, Amount, AssetId, Transfer};
use ahash::AHashMap;

/// Flow analysis: net/gross inflows and outflows per (address, asset).
pub struct FlowAnalysis {
    deltas: AHashMap<(Address, AssetId), i128>,
    inflows: AHashMap<(Address, AssetId), Amount>,
    outflows: AHashMap<(Address, AssetId), Amount>,
}

impl FlowAnalysis {
    pub fn from_transfers(transfers: &[Transfer]) -> Self {
        let mut deltas = AHashMap::new();
        let mut inflows = AHashMap::new();
        let mut outflows = AHashMap::new();

        for transfer in transfers {
            let asset_id = transfer.asset.id.clone();
            let sender_key = (transfer.from, asset_id.clone());
            let receiver_key = (transfer.to, asset_id.clone());

            *deltas.entry(sender_key.clone()).or_insert(0) -= transfer.amount.raw() as i128;
            let out = outflows.entry(sender_key).or_insert(Amount::ZERO);
            *out = (*out).saturating_add(transfer.amount);

            *deltas.entry(receiver_key.clone()).or_insert(0) += transfer.amount.raw() as i128;
            let inp = inflows.entry(receiver_key).or_insert(Amount::ZERO);
            *inp = (*inp).saturating_add(transfer.amount);
        }

        Self {
            deltas,
            inflows,
            outflows,
        }
    }

    pub fn net_flow(&self, address: &Address, asset: &AssetId) -> i128 {
        self.deltas
            .get(&(*address, asset.clone()))
            .copied()
            .unwrap_or(0)
    }

    pub fn gross_inflow(&self, address: &Address, asset: &AssetId) -> Amount {
        self.inflows
            .get(&(*address, asset.clone()))
            .copied()
            .unwrap_or(Amount::ZERO)
    }

    pub fn gross_outflow(&self, address: &Address, asset: &AssetId) -> Amount {
        self.outflows
            .get(&(*address, asset.clone()))
            .copied()
            .unwrap_or(Amount::ZERO)
    }

    /// True if net flow is near zero vs gross (flash-loan pattern).
    pub fn is_flash_loan_pattern(
        &self,
        address: &Address,
        asset: &AssetId,
        max_fee_bps: u32,
    ) -> bool {
        let net = self.net_flow(address, asset).abs() as u128;
        let gross_in = self.gross_inflow(address, asset).raw();
        let gross_out = self.gross_outflow(address, asset).raw();
        if gross_in == 0 || gross_out == 0 {
            return false;
        }
        let gross_max = gross_in.max(gross_out);
        let fee_threshold = (gross_max * max_fee_bps as u128) / 10000;
        net <= fee_threshold && gross_max > 0
    }

    pub fn addresses_for_asset(&self, asset: &AssetId) -> Vec<Address> {
        self.deltas
            .keys()
            .filter(|(_, a)| a == asset)
            .map(|(addr, _)| *addr)
            .collect()
    }
}
