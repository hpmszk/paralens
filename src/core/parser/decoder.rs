use crate::core::error::DecodeError;
use crate::core::types::{Address, Amount};

/// ABI decoding utilities for logs and calldata.
pub struct AbiDecoder;

impl AbiDecoder {
    /// Decode address from 32-byte topic (last 20 bytes).
    pub fn decode_address(topic: &[u8]) -> Result<Address, DecodeError> {
        if topic.len() < 32 {
            return Err(DecodeError::InsufficientData {
                expected: 32,
                got: topic.len(),
            });
        }
        Address::from_slice(&topic[12..32]).map_err(|_| DecodeError::InvalidEncoding)
    }

    /// Decode uint256 to Amount from data at offset.
    pub fn decode_uint256(data: &[u8], offset: usize) -> Result<Amount, DecodeError> {
        if data.len() < offset + 32 {
            return Err(DecodeError::InsufficientData {
                expected: offset + 32,
                got: data.len(),
            });
        }
        Amount::from_be_bytes(&data[offset..offset + 32])
    }

    /// Decode uint256 to usize (for array lengths/offsets).
    pub fn decode_uint256_usize(data: &[u8], offset: usize) -> Result<usize, DecodeError> {
        if data.len() < offset + 32 {
            return Err(DecodeError::InsufficientData {
                expected: offset + 32,
                got: data.len(),
            });
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&data[offset + 24..offset + 32]);
        Ok(u64::from_be_bytes(bytes) as usize)
    }

    /// Decode 32-byte token ID at offset.
    pub fn decode_token_id(data: &[u8], offset: usize) -> Result<[u8; 32], DecodeError> {
        if data.len() < offset + 32 {
            return Err(DecodeError::InsufficientData {
                expected: offset + 32,
                got: data.len(),
            });
        }
        let mut token_id = [0u8; 32];
        token_id.copy_from_slice(&data[offset..offset + 32]);
        Ok(token_id)
    }
}
