use crate::core::metadata::registry::AddressRole;
use crate::core::types::{Address, AssetId, AssetKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Evidence {
    Transfer { index: usize },
    AddressRole { address: Address, role: AddressRole },
    AssetKind { asset: AssetId, kind: AssetKind },
    NetFlow {
        address: Address,
        asset: AssetId,
        amount: i128,
    },
    GrossFlow {
        address: Address,
        asset: AssetId,
        inflow: u128,
        outflow: u128,
    },
    Note(String),
}

impl Evidence {
    pub fn transfer(index: usize) -> Self {
        Self::Transfer { index }
    }

    pub fn address_role(address: Address, role: AddressRole) -> Self {
        Self::AddressRole { address, role }
    }

    pub fn asset_kind(asset: AssetId, kind: AssetKind) -> Self {
        Self::AssetKind { asset, kind }
    }

    pub fn net_flow(address: Address, asset: AssetId, amount: i128) -> Self {
        Self::NetFlow {
            address,
            asset,
            amount,
        }
    }

    pub fn note(s: impl Into<String>) -> Self {
        Self::Note(s.into())
    }
}
