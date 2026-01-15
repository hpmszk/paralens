use super::primitives::Address;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Unique identifier for any blockchain asset.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssetId {
    Native,
    Erc20 { contract: Address },
    Erc721 {
        contract: Address,
        #[serde(with = "hex_bytes")]
        token_id: [u8; 32],
    },
    Erc1155 {
        contract: Address,
        #[serde(with = "hex_bytes")]
        token_id: [u8; 32],
    },
}

impl AssetId {
    pub fn standard(&self) -> TokenStandard {
        match self {
            Self::Native => TokenStandard::Native,
            Self::Erc20 { .. } => TokenStandard::Erc20,
            Self::Erc721 { .. } => TokenStandard::Erc721,
            Self::Erc1155 { .. } => TokenStandard::Erc1155,
        }
    }

    pub fn contract(&self) -> Option<&Address> {
        match self {
            Self::Native => None,
            Self::Erc20 { contract } => Some(contract),
            Self::Erc721 { contract, .. } => Some(contract),
            Self::Erc1155 { contract, .. } => Some(contract),
        }
    }

    pub fn is_fungible(&self) -> bool {
        matches!(self, Self::Native | Self::Erc20 { .. })
    }

    pub fn is_nft(&self) -> bool {
        matches!(self, Self::Erc721 { .. } | Self::Erc1155 { .. })
    }
}

impl fmt::Debug for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native => write!(f, "Native"),
            Self::Erc20 { contract } => write!(f, "ERC20({})", contract),
            Self::Erc721 { contract, token_id } => {
                write!(f, "ERC721({}, #{})", contract, hex::encode(&token_id[28..]))
            }
            Self::Erc1155 { contract, token_id } => {
                write!(f, "ERC1155({}, #{})", contract, hex::encode(&token_id[28..]))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenStandard {
    Native,
    Erc20,
    Erc721,
    Erc1155,
}

/// Semantic classification of asset purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Fungible,
    Nft,
    Receipt,
    Debt,
    Wrapped,
    Governance,
    Unknown,
}

/// Asset with metadata.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub id: AssetId,
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub decimals: u8,
    pub kind: AssetKind,
}

impl Asset {
    pub fn native(symbol: impl Into<String>) -> Self {
        Self {
            id: AssetId::Native,
            symbol: symbol.into(),
            name: None,
            decimals: 18,
            kind: AssetKind::Fungible,
        }
    }

    pub fn erc20(contract: Address, symbol: impl Into<String>, decimals: u8) -> Self {
        Self {
            id: AssetId::Erc20 { contract },
            symbol: symbol.into(),
            name: None,
            decimals,
            kind: AssetKind::Fungible,
        }
    }

    pub fn erc721(contract: Address, token_id: [u8; 32], symbol: impl Into<String>) -> Self {
        Self {
            id: AssetId::Erc721 { contract, token_id },
            symbol: symbol.into(),
            name: None,
            decimals: 0,
            kind: AssetKind::Nft,
        }
    }

    pub fn erc1155(contract: Address, token_id: [u8; 32], symbol: impl Into<String>) -> Self {
        Self {
            id: AssetId::Erc1155 { contract, token_id },
            symbol: symbol.into(),
            name: None,
            decimals: 0,
            kind: AssetKind::Nft,
        }
    }

    pub fn with_kind(mut self, kind: AssetKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

impl fmt::Debug for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:?})", self.symbol, self.id)
    }
}

mod hex_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&format!("0x{}", hex::encode(bytes)))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 32], D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let s = s.strip_prefix("0x").unwrap_or(&s);
        let bytes = hex::decode(s).map_err(serde::de::Error::custom)?;
        if bytes.len() != 32 {
            return Err(serde::de::Error::custom("Expected 32 bytes"));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        Ok(arr)
    }
}
