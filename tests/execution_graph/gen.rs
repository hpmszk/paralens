use proptest::prelude::*;

use crate::fixtures::{addr, attribution, frame, transfer};
use paralens::enrichment::EnrichedTransfer;
use paralens::reconstruction::{AssetId, Transfer};

pub fn arb_fixture() -> impl Strategy<Value = (Vec<paralens::reconstruction::attribution::ExecutionFrame>, Vec<Transfer>, Vec<EnrichedTransfer>)> {
    (1usize..12, prop::collection::vec(0u8..40u8, 0..24)).prop_map(|(frame_len, raw)| {
        let mut frames = Vec::with_capacity(frame_len);
        frames.push(frame(0, vec![]));
        for idx in 1..frame_len {
            let selector = raw.get(idx).copied().unwrap_or(0) % 3;
            let path = match selector {
                0 => vec![((idx - 1) % 3) as u32],
                1 => vec![0, ((idx - 1) % 3) as u32],
                _ => vec![0, 0, ((idx - 1) % 3) as u32],
            };
            frames.push(frame(idx, path));
        }

        let transfer_len = raw.len().min(20);
        let mut canonical = Vec::with_capacity(transfer_len);
        let mut enriched = Vec::with_capacity(transfer_len);
        for idx in 0..transfer_len {
            let frame_index = raw[idx] as usize % frame_len;
            let from = addr((raw[idx] % 10) + 1);
            let to = addr((raw[idx] % 10) + 11);
            let asset = if idx % 2 == 0 {
                AssetId::Erc20(addr((idx % 20) as u8 + 1))
            } else {
                AssetId::NativeEth
            };
            let (t, e) = transfer(idx, frame_index, from, to, asset, addr(99));
            canonical.push(t);
            enriched.push(e);
        }

        (attribution(frames).frames, canonical, enriched)
    })
}
