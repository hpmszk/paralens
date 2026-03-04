//! Exchange: address A has ≥1 asset with net > 0 and ≥1 with net < 0; each asset is primarily
//! inbound or primarily outbound (95% majority). net == 0 is excluded (no Exchange).

use std::collections::HashSet;

use alloy_primitives::{Address, U256};

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

/// Majority ratio in percent (95): allow small counter-flows (refunds, dust).
const EXCHANGE_MAJORITY_PERCENT: u32 = 95;

/// Primarily outbound: net < 0 and gross_out >= 95% of gross_in (or gross_in == 0).
fn primarily_outbound(entry: &crate::engine::flow::FlowEntry) -> bool {
    if entry.net >= alloy_primitives::I256::ZERO {
        return false;
    }
    let zero = U256::ZERO;
    if entry.gross_in == zero {
        return true;
    }
    entry.gross_out * U256::from(100) >= entry.gross_in * U256::from(EXCHANGE_MAJORITY_PERCENT)
}

/// Primarily inbound: net > 0 and gross_in >= 95% of gross_out (or gross_out == 0).
fn primarily_inbound(entry: &crate::engine::flow::FlowEntry) -> bool {
    if entry.net <= alloy_primitives::I256::ZERO {
        return false;
    }
    let zero = U256::ZERO;
    if entry.gross_out == zero {
        return true;
    }
    entry.gross_in * U256::from(100) >= entry.gross_out * U256::from(EXCHANGE_MAJORITY_PERCENT)
}

fn asset_primarily_in_or_out(entry: &crate::engine::flow::FlowEntry) -> bool {
    primarily_inbound(entry) || primarily_outbound(entry)
}

/// For address A: S_pos = assets with net > 0, S_neg = assets with net < 0. Exchange requires
/// Count(Δ < 0) >= 1, Count(Δ > 0) >= 1, and at least two different assets. Each asset must be
/// purely inbound or purely outbound (gross_in > 0 XOR gross_out > 0). Only unclaimed transfers.
pub fn detect(
    ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let mut out = Vec::new();
    let mut by_addr: std::collections::HashMap<
        Address,
        Vec<(AssetId, crate::engine::flow::FlowEntry)>,
    > = std::collections::HashMap::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net == alloy_primitives::I256::ZERO {
            continue;
        }
        if !asset_primarily_in_or_out(entry) {
            continue;
        }
        by_addr
            .entry(*addr)
            .or_default()
            .push((*asset, entry.clone()));
    }
    let mut addrs: Vec<_> = by_addr.iter().collect();
    addrs.sort_by_key(|(addr, _)| addr.0);
    let mut local_claimed: HashSet<usize> = HashSet::new();
    for (addr, assets_entries) in addrs {
        let has_pos = assets_entries
            .iter()
            .any(|(_, e)| e.net > alloy_primitives::I256::ZERO);
        let has_neg = assets_entries
            .iter()
            .any(|(_, e)| e.net < alloy_primitives::I256::ZERO);
        if !has_pos || !has_neg {
            continue;
        }
        let assets: Vec<AssetId> = assets_entries.iter().map(|(a, _)| *a).collect();
        if assets.len() < 2 {
            continue;
        }
        let asset_set: HashSet<AssetId> = assets.iter().copied().collect();
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                !claimed.contains(ix)
                    && !local_claimed.contains(ix)
                    && (t.from == *addr || t.to == *addr)
                    && asset_set.contains(&t.asset)
            })
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
        }
        for r in &transfer_refs {
            local_claimed.insert(r.0);
        }
        out.push(Primitive::new(
            PrimitiveKind::Exchange,
            vec![*addr],
            assets,
            transfer_refs,
        ));
    }
    out
}
