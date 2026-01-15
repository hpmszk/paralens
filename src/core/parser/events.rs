//! Decode ERC20/721/1155 transfer events from raw logs.

use crate::core::error::DecodeError;
use crate::core::parser::decoder::AbiDecoder;
use crate::core::types::{Address, Amount};

/// Event topic0 signatures (keccak256 of event signature).
pub mod signatures {
    /// Transfer(address,address,uint256)
    pub const ERC20_TRANSFER: [u8; 32] = [
        0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d,
        0xaa, 0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23,
        0xb3, 0xef,
    ];

    /// TransferSingle(address,address,address,address,uint256,uint256)
    pub const ERC1155_TRANSFER_SINGLE: [u8; 32] = [
        0xc3, 0xd5, 0x81, 0x68, 0xc5, 0xae, 0x73, 0x97, 0x73, 0x1d, 0x06, 0x3d, 0x5b, 0xbf, 0x3d,
        0x65, 0x78, 0x54, 0x42, 0x73, 0x43, 0xf4, 0xc0, 0x83, 0x24, 0x0f, 0x7a, 0xac, 0xaa, 0x2d,
        0x0f, 0x62,
    ];

    /// TransferBatch(address,address,address,address,uint256[],uint256[])
    pub const ERC1155_TRANSFER_BATCH: [u8; 32] = [
        0x4a, 0x39, 0xdc, 0x06, 0xd4, 0xc0, 0xdb, 0xc6, 0x4b, 0x70, 0xaf, 0x90, 0xfd, 0x69, 0x8a,
        0x23, 0x3a, 0x51, 0x8a, 0xa5, 0xd0, 0x7e, 0x59, 0x5d, 0x98, 0x3b, 0x8c, 0x05, 0x26, 0xc8,
        0xf7, 0xfb,
    ];
}

/// Raw log from chain (address, topics, data).
#[derive(Debug, Clone)]
pub struct RawLog {
    pub address: Address,
    pub topics: Vec<Vec<u8>>,
    pub data: Vec<u8>,
}

/// Decoded transfer event.
#[derive(Debug, Clone)]
pub enum TransferEvent {
    Erc20 {
        contract: Address,
        from: Address,
        to: Address,
        amount: Amount,
    },
    Erc721 {
        contract: Address,
        from: Address,
        to: Address,
        token_id: [u8; 32],
    },
    Erc1155Single {
        contract: Address,
        operator: Address,
        from: Address,
        to: Address,
        token_id: [u8; 32],
        amount: Amount,
    },
    Erc1155Batch {
        contract: Address,
        operator: Address,
        from: Address,
        to: Address,
        token_ids: Vec<[u8; 32]>,
        amounts: Vec<Amount>,
    },
}

/// Decoder for transfer events.
pub trait EventDecoder: Send + Sync {
    fn decode(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError>;
}

/// ERC20 Transfer(address indexed from, address indexed to, uint256 value).
pub struct Erc20Decoder;

impl EventDecoder for Erc20Decoder {
    fn decode(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError> {
        if log.topics.len() != 3 {
            return Ok(None);
        }
        if log.topics[0].len() != 32 || log.topics[0].as_slice() != &signatures::ERC20_TRANSFER[..] {
            return Ok(None);
        }
        let from = AbiDecoder::decode_address(&log.topics[1])?;
        let to = AbiDecoder::decode_address(&log.topics[2])?;
        let amount = if log.data.len() >= 32 {
            AbiDecoder::decode_uint256(&log.data, 0)?
        } else {
            Amount::ZERO
        };
        Ok(Some(TransferEvent::Erc20 {
            contract: log.address,
            from,
            to,
            amount,
        }))
    }
}

/// ERC721 Transfer(address indexed from, address indexed to, uint256 indexed tokenId).
pub struct Erc721Decoder;

impl EventDecoder for Erc721Decoder {
    fn decode(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError> {
        if log.topics.len() != 4 {
            return Ok(None);
        }
        if log.topics[0].len() != 32 || log.topics[0].as_slice() != &signatures::ERC20_TRANSFER[..] {
            return Ok(None);
        }
        if !log.data.is_empty() {
            return Ok(None);
        }
        let from = AbiDecoder::decode_address(&log.topics[1])?;
        let to = AbiDecoder::decode_address(&log.topics[2])?;
        if log.topics[3].len() != 32 {
            return Err(DecodeError::InsufficientData {
                expected: 32,
                got: log.topics[3].len(),
            });
        }
        let mut token_id = [0u8; 32];
        token_id.copy_from_slice(&log.topics[3]);
        Ok(Some(TransferEvent::Erc721 {
            contract: log.address,
            from,
            to,
            token_id,
        }))
    }
}

/// ERC1155 TransferSingle and TransferBatch.
pub struct Erc1155Decoder;

impl EventDecoder for Erc1155Decoder {
    fn decode(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError> {
        if log.topics.is_empty() || log.topics[0].len() != 32 {
            return Ok(None);
        }
        if log.topics[0].as_slice() == &signatures::ERC1155_TRANSFER_SINGLE[..] {
            self.decode_single(log)
        } else if log.topics[0].as_slice() == &signatures::ERC1155_TRANSFER_BATCH[..] {
            self.decode_batch(log)
        } else {
            Ok(None)
        }
    }
}

impl Erc1155Decoder {
    fn decode_single(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError> {
        if log.topics.len() != 4 {
            return Err(DecodeError::InvalidTopicCount {
                expected: 4,
                got: log.topics.len(),
            });
        }
        let operator = AbiDecoder::decode_address(&log.topics[1])?;
        let from = AbiDecoder::decode_address(&log.topics[2])?;
        let to = AbiDecoder::decode_address(&log.topics[3])?;
        if log.data.len() < 64 {
            return Err(DecodeError::InsufficientData {
                expected: 64,
                got: log.data.len(),
            });
        }
        let token_id = AbiDecoder::decode_token_id(&log.data, 0)?;
        let amount = AbiDecoder::decode_uint256(&log.data, 32)?;
        Ok(Some(TransferEvent::Erc1155Single {
            contract: log.address,
            operator,
            from,
            to,
            token_id,
            amount,
        }))
    }

    fn decode_batch(&self, log: &RawLog) -> Result<Option<TransferEvent>, DecodeError> {
        if log.topics.len() != 4 {
            return Err(DecodeError::InvalidTopicCount {
                expected: 4,
                got: log.topics.len(),
            });
        }
        let operator = AbiDecoder::decode_address(&log.topics[1])?;
        let from = AbiDecoder::decode_address(&log.topics[2])?;
        let to = AbiDecoder::decode_address(&log.topics[3])?;
        if log.data.len() < 64 {
            return Err(DecodeError::InsufficientData {
                expected: 64,
                got: log.data.len(),
            });
        }
        let ids_offset = AbiDecoder::decode_uint256_usize(&log.data, 0)?;
        if ids_offset >= log.data.len() {
            return Err(DecodeError::OffsetOutOfBounds {
                offset: ids_offset,
                data_len: log.data.len(),
            });
        }
        let ids_len = AbiDecoder::decode_uint256_usize(&log.data, ids_offset)?;
        let ids_start = ids_offset + 32;

        let values_offset = AbiDecoder::decode_uint256_usize(&log.data, 32)?;
        if values_offset >= log.data.len() {
            return Err(DecodeError::OffsetOutOfBounds {
                offset: values_offset,
                data_len: log.data.len(),
            });
        }
        let values_len = AbiDecoder::decode_uint256_usize(&log.data, values_offset)?;
        let values_start = values_offset + 32;

        if ids_len != values_len {
            return Err(DecodeError::ArrayLengthMismatch {
                ids_len,
                values_len,
            });
        }

        let mut token_ids = Vec::with_capacity(ids_len);
        let mut amounts = Vec::with_capacity(values_len);

        for i in 0..ids_len {
            let id_offset = ids_start + (i * 32);
            let value_offset = values_start + (i * 32);
            if log.data.len() < id_offset + 32 || log.data.len() < value_offset + 32 {
                return Err(DecodeError::InsufficientData {
                    expected: id_offset.max(value_offset) + 32,
                    got: log.data.len(),
                });
            }
            token_ids.push(AbiDecoder::decode_token_id(&log.data, id_offset)?);
            amounts.push(AbiDecoder::decode_uint256(&log.data, value_offset)?);
        }

        Ok(Some(TransferEvent::Erc1155Batch {
            contract: log.address,
            operator,
            from,
            to,
            token_ids,
            amounts,
        }))
    }
}
