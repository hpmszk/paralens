use super::{AssetId, Movement};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AssetSortKey {
    discriminant: u8,
    data: [u8; 52],
    len: u8,
}

impl AssetSortKey {
    pub(crate) fn from_asset(asset: &AssetId) -> Self {
        let mut data = [0u8; 52];
        let (discriminant, len) = match asset {
            AssetId::NativeEth => (0, 0),
            AssetId::Erc20(address) => {
                data[..20].copy_from_slice(address.as_slice());
                (1, 20)
            }
            AssetId::Nft(address, token_id) => {
                data[..20].copy_from_slice(address.as_slice());
                data[20..52].copy_from_slice(&token_id.to_be_bytes::<32>());
                (2, 52)
            }
            AssetId::Erc1155(address, token_id) => {
                data[..20].copy_from_slice(address.as_slice());
                data[20..52].copy_from_slice(&token_id.to_be_bytes::<32>());
                (3, 52)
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
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AssetSortKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.discriminant
            .cmp(&other.discriminant)
            .then_with(|| self.data[..self.len as usize].cmp(&other.data[..other.len as usize]))
    }
}

pub fn canonicalize_movements(mut movements: Vec<Movement>) -> Vec<Movement> {
    movements.retain(|m| !m.amount.is_zero() && m.from != m.to);
    movements.sort_by_cached_key(|m| {
        (
            m.execution_index,
            m.call_depth,
            m.log_index.unwrap_or(u32::MAX),
            m.trace_raw_index.unwrap_or(u32::MAX),
            m.from.0,
            m.to.0,
            AssetSortKey::from_asset(&m.asset),
            m.amount,
        )
    });
    movements
}
