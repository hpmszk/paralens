//! Stack-allocated sort key for [`AssetId`](crate::engine::reconstruction::AssetId).

use std::cmp::Ordering;

use crate::engine::reconstruction::AssetId;

/// Stack-allocated sort key for `AssetId` (max 20 + 32 byte payload).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetSortKey {
    discriminant: u8,
    data: [u8; 52],
    len: u8,
}

impl AssetSortKey {
    #[inline]
    pub fn from_asset(a: &AssetId) -> Self {
        let mut data = [0u8; 52];
        let (discriminant, len) = match a {
            AssetId::NativeEth => (0u8, 0u8),
            AssetId::Erc20(addr) => {
                data[..20].copy_from_slice(addr.as_slice());
                (1u8, 20u8)
            }
            AssetId::Nft(addr, id) => {
                data[..20].copy_from_slice(addr.as_slice());
                data[20..52].copy_from_slice(&id.to_be_bytes::<32>());
                (2u8, 52u8)
            }
            AssetId::Erc1155(addr, id) => {
                data[..20].copy_from_slice(addr.as_slice());
                data[20..52].copy_from_slice(&id.to_be_bytes::<32>());
                (3u8, 52u8)
            }
        };
        Self {
            discriminant,
            data,
            len,
        }
    }
}

impl PartialOrd for AssetSortKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AssetSortKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.discriminant
            .cmp(&other.discriminant)
            .then_with(|| {
                let sa = self.len as usize;
                let sb = other.len as usize;
                self.data[..sa].cmp(&other.data[..sb])
            })
    }
}
