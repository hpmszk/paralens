//! Live readers for [`VenuePosition`]: one exact point read per holder and block.

use alloy_primitives::{Address, B256, U256};
use async_trait::async_trait;

use crate::adapters::erc20::Erc20Reader;
use crate::adapters::morpho_blue::MorphoBlueReader;
use crate::adapters::rpc::RpcClient;
use crate::adapters::AdapterError;
use crate::positions::venue::{MorphoRole, VenuePosition, VenuePositionReader};

/// Build the reader for `position` on the chain `rpc` serves.
///
/// # Errors
/// [`AdapterError::UnknownChain`] when the venue has no deployment configured
/// on this chain, or when the position's identifier does not parse.
pub fn live_venue_reader(
    rpc: &RpcClient,
    position: &VenuePosition,
) -> Result<Box<dyn VenuePositionReader>, AdapterError> {
    match position {
        VenuePosition::AaveReserveToken { token, .. } => {
            // Gated on the same table as the Aave pool reader, so the two cannot
            // drift: `balanceOf` on a chain with nothing deployed decodes empty
            // data to zero — a holder that "left", rather than a read that
            // could not happen.
            let chain_id = rpc.chain_id();
            if crate::adapters::aave_v3::pool_for_chain(chain_id).is_none() {
                return Err(AdapterError::UnknownChain {
                    protocol: "aave_v3",
                    chain_id,
                });
            }
            let token: Address = token.parse().map_err(|_| AdapterError::UnknownChain {
                protocol: "aave_v3 (unparseable aToken address)",
                chain_id,
            })?;
            Ok(Box::new(AaveTokenPosition(Erc20Reader::new(
                rpc.clone(),
                token,
            ))))
        }
        VenuePosition::MorphoMarket { market, role, .. } => {
            let id: B256 = market.parse().map_err(|_| AdapterError::UnknownChain {
                protocol: "morpho_blue (unparseable market id)",
                chain_id: rpc.chain_id(),
            })?;
            Ok(Box::new(MorphoRolePosition {
                reader: MorphoBlueReader::for_chain(rpc.clone(), id)?,
                role: *role,
            }))
        }
    }
}

/// An aToken's `balanceOf`: the supplied underlying, interest included.
struct AaveTokenPosition(Erc20Reader);

#[async_trait]
impl VenuePositionReader for AaveTokenPosition {
    async fn position(&self, holder: Address, block: u64) -> Result<U256, AdapterError> {
        self.0.balance_of(holder, block).await
    }
}

/// One role in one Morpho market.
struct MorphoRolePosition {
    reader: MorphoBlueReader,
    role: MorphoRole,
}

#[async_trait]
impl VenuePositionReader for MorphoRolePosition {
    async fn position(&self, holder: Address, block: u64) -> Result<U256, AdapterError> {
        self.reader.role_assets(holder, self.role, block).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(chain: u64) -> RpcClient {
        RpcClient::new("http://invalid".to_string(), chain)
    }

    const ATOKEN: &str = "0x4f5923fc5fd4a93352581b38b7cd26943012decf";
    const MARKET: &str = "0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354";

    #[test]
    fn readers_build_on_supported_chains() {
        for chain in [1, 8453] {
            let aave = VenuePosition::AaveReserveToken {
                token: ATOKEN.into(),
                decimals: None,
            };
            assert!(
                live_venue_reader(&rpc(chain), &aave).is_ok(),
                "aave on {chain}"
            );
            let morpho = VenuePosition::MorphoMarket {
                market: MARKET.into(),
                role: MorphoRole::Collateral,
                decimals: None,
            };
            assert!(
                live_venue_reader(&rpc(chain), &morpho).is_ok(),
                "morpho on {chain}"
            );
        }
    }

    #[test]
    fn an_unsupported_chain_refuses_rather_than_reading_zero() {
        let aave = VenuePosition::AaveReserveToken {
            token: ATOKEN.into(),
            decimals: None,
        };
        assert!(matches!(
            live_venue_reader(&rpc(999_999), &aave),
            Err(AdapterError::UnknownChain { .. })
        ));
        let morpho = VenuePosition::MorphoMarket {
            market: MARKET.into(),
            role: MorphoRole::Supply,
            decimals: None,
        };
        assert!(matches!(
            live_venue_reader(&rpc(999_999), &morpho),
            Err(AdapterError::UnknownChain { .. })
        ));
    }
}
