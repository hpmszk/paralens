use crate::core::classifier::evidence::Evidence;
use crate::core::classifier::pattern::{Classification, PatternMatcher};
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::{AssetKind, TransactionContext};

pub struct NftMintMatcher;

impl PatternMatcher for NftMintMatcher {
    fn id(&self) -> &str {
        "nft_mint"
    }
    fn name(&self) -> &str {
        "NFT Mint"
    }
    fn priority(&self) -> u32 {
        85
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let payments: Vec<_> = ctx
            .outgoing()
            .filter(|t| t.asset.id.contract().is_none() && t.amount.raw() > 0)
            .collect();
        let mints: Vec<_> = ctx
            .incoming()
            .filter(|t| {
                t.from == registry.zero_address()
                    && registry.get_asset_kind(&t.asset.id) == AssetKind::Nft
            })
            .collect();
        if payments.is_empty() || mints.is_empty() {
            return None;
        }
        let nft_count = mints.len();
        let total_paid: u128 = payments.iter().map(|t| t.amount.raw()).sum();
        let summary = if nft_count == 1 {
            format!("Minted NFT {} (paid {} wei)", mints[0].asset.symbol, total_paid)
        } else {
            format!("Minted {} NFTs (paid {} wei)", nft_count, total_paid)
        };
        let mut c = Classification::new(self.id(), self.name(), summary);
        for t in payments.iter().chain(mints.iter()) {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}

pub struct NftTransferMatcher;

impl PatternMatcher for NftTransferMatcher {
    fn id(&self) -> &str {
        "nft_transfer"
    }
    fn name(&self) -> &str {
        "NFT Transfer"
    }
    fn priority(&self) -> u32 {
        70
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        _analysis: &FlowAnalysis,
    ) -> Option<Classification> {
        let transfers: Vec<_> = ctx
            .outgoing()
            .filter(|t| {
                registry.get_asset_kind(&t.asset.id) == AssetKind::Nft && !t.involves_zero()
            })
            .collect();
        if transfers.is_empty() {
            return None;
        }
        for t in &transfers {
            for edge in &ctx.transfers {
                if edge.asset.id == t.asset.id && edge.involves_zero() {
                    return None;
                }
            }
        }
        let count = transfers.len();
        let summary = if count == 1 {
            format!(
                "Transferred NFT {} to {}",
                transfers[0].asset.symbol, transfers[0].to
            )
        } else {
            format!("Transferred {} NFTs", count)
        };
        let mut c = Classification::new(self.id(), self.name(), summary);
        for t in transfers {
            c.add_evidence(Evidence::transfer(t.index));
        }
        Some(c)
    }
}
