//! Shared address / asset string formatting for API serializers.

use alloy_primitives::Address;

use crate::engine::AssetId;

pub(crate) fn addr_hex(a: &Address) -> String {
    format!("0x{}", hex::encode(a.as_slice()))
}

pub(crate) fn asset_symbol(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => format!("0x{}", hex::encode(addr.as_slice())),
        AssetId::Nft(addr, id) => format!("0x{}#{}", hex::encode(addr.as_slice()), id),
        AssetId::Erc1155(addr, id) => format!("0x{}#{}", hex::encode(addr.as_slice()), id),
    }
}

pub(crate) fn asset_addr(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "native".to_string(),
        AssetId::Erc20(addr) | AssetId::Nft(addr, _) | AssetId::Erc1155(addr, _) => {
            format!("0x{}", hex::encode(addr.as_slice()))
        }
    }
}
