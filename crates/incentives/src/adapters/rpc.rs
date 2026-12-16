//! Minimal JSON-RPC over HTTP: `eth_call`, block lookup, and
//! timestamp-to-block search.

use alloy_primitives::Address;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("rpc transport: {0}")]
    Transport(String),
    #[error("rpc error {code}: {message}")]
    Node { code: i64, message: String },
    #[error("rpc returned a malformed response: {0}")]
    Malformed(String),
    #[error("no block found at or before timestamp {0}")]
    NoBlockAtTimestamp(i64),
    /// The endpoint serves a different chain than the client was told.
    ///
    /// The last gap a campaign-versus-RPC check cannot close on its own: that
    /// check compares the campaign's chain against what the caller *declared*,
    /// and a declaration is not a measurement.
    #[error(
        "endpoint serves chain {reported} but was configured as chain {declared}; \
         refusing to read it as chain {declared}"
    )]
    ChainMismatch { declared: u64, reported: u64 },
}

/// A block's number and timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockRef {
    pub number: u64,
    pub timestamp: i64,
}

/// JSON-RPC client. One endpoint, one chain.
#[derive(Debug, Clone)]
pub struct RpcClient {
    http: reqwest::Client,
    url: String,
    chain_id: u64,
}

impl RpcClient {
    #[must_use]
    pub fn new(url: impl Into<String>, chain_id: u64) -> Self {
        Self {
            http: reqwest::Client::new(),
            url: url.into(),
            chain_id,
        }
    }

    #[must_use]
    pub fn chain_id(&self) -> u64 {
        self.chain_id
    }

    async fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcError> {
        let body = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        let response = self
            .http
            .post(&self.url)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|error| RpcError::Transport(error.to_string()))?;
        let payload: serde_json::Value = response
            .json()
            .await
            .map_err(|error| RpcError::Transport(error.to_string()))?;

        if let Some(error) = payload.get("error") {
            return Err(RpcError::Node {
                code: error
                    .get("code")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
                message: error
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown")
                    .to_string(),
            });
        }
        payload
            .get("result")
            .cloned()
            .ok_or_else(|| RpcError::Malformed(format!("{method}: no result field")))
    }

    /// Ask the endpoint which chain it actually serves.
    ///
    /// [`Self::chain_id`] is what the caller *declared*, usually from a CLI
    /// flag. This is what the node *reports*. The two disagreeing is the last
    /// way a run can still read the wrong chain after the campaign-versus-RPC
    /// guard: declare `--chain 8453`, point at a mainnet URL, and every check
    /// upstream agrees while every read goes to Ethereum.
    ///
    /// # Errors
    /// Transport or malformed-response errors from the endpoint.
    pub async fn reported_chain_id(&self) -> Result<u64, RpcError> {
        let result = self.request("eth_chainId", json!([])).await?;
        parse_quantity(&result)
    }

    /// Confirm the endpoint serves the chain this client claims.
    ///
    /// # Errors
    /// [`RpcError::ChainMismatch`] when the node reports a different chain, or
    /// a transport error when it cannot be asked.
    pub async fn verify_chain(&self) -> Result<(), RpcError> {
        let reported = self.reported_chain_id().await?;
        paralens_verify::chain::check_reported_chain(self.chain_id, reported).map_err(|mismatch| {
            RpcError::ChainMismatch {
                declared: mismatch.declared,
                reported: mismatch.reported,
            }
        })
    }

    /// `eth_call` at a specific block, returning the raw return data.
    pub async fn call(&self, to: Address, data: Vec<u8>, block: u64) -> Result<Vec<u8>, RpcError> {
        let result = self
            .request(
                "eth_call",
                json!([
                    {"to": format!("{to:#x}"), "data": format!("0x{}", hex::encode(data))},
                    format!("0x{block:x}")
                ]),
            )
            .await?;
        let text = result
            .as_str()
            .ok_or_else(|| RpcError::Malformed("eth_call result is not a string".into()))?;
        hex::decode(text.trim_start_matches("0x"))
            .map_err(|error| RpcError::Malformed(format!("eth_call result: {error}")))
    }

    /// Current head.
    pub async fn latest_block(&self) -> Result<BlockRef, RpcError> {
        let number = self.request("eth_blockNumber", json!([])).await?;
        let number = parse_quantity(&number)?;
        self.block_by_number(number).await
    }

    pub async fn block_by_number(&self, number: u64) -> Result<BlockRef, RpcError> {
        let block = self
            .request(
                "eth_getBlockByNumber",
                json!([format!("0x{number:x}"), false]),
            )
            .await?;
        let timestamp = block
            .get("timestamp")
            .ok_or_else(|| RpcError::Malformed("block has no timestamp".into()))?;
        Ok(BlockRef {
            number,
            timestamp: i64::try_from(parse_quantity(timestamp)?)
                .map_err(|_| RpcError::Malformed("block timestamp out of range".into()))?,
        })
    }

    /// `eth_getLogs` over a block range.
    ///
    /// `topics` is passed through verbatim, so a caller can pin `topic0` and
    /// leave later positions open with `null`.
    pub async fn get_logs(
        &self,
        address: Address,
        topics: Vec<serde_json::Value>,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<LogEntry>, RpcError> {
        let result = self
            .request(
                "eth_getLogs",
                json!([{
                    "address": format!("{address:#x}"),
                    "topics": topics,
                    "fromBlock": format!("0x{from_block:x}"),
                    "toBlock": format!("0x{to_block:x}"),
                }]),
            )
            .await?;
        let entries = result
            .as_array()
            .ok_or_else(|| RpcError::Malformed("eth_getLogs result is not an array".into()))?;
        entries.iter().map(parse_log).collect()
    }

    /// The last block at or before `timestamp`.
    ///
    /// Binary search over block numbers rather than an external index, so the
    /// mapping is chain truth and needs no third party. `low` bounds the search
    /// and should be a block known to precede the target.
    pub async fn block_at_timestamp(&self, timestamp: i64, low: u64) -> Result<BlockRef, RpcError> {
        let head = self.latest_block().await?;
        if timestamp >= head.timestamp {
            return Ok(head);
        }
        let mut low = self.block_by_number(low).await?;
        if timestamp < low.timestamp {
            return Err(RpcError::NoBlockAtTimestamp(timestamp));
        }
        let mut high = head;

        // Invariant: low.timestamp <= timestamp < high.timestamp.
        while high.number - low.number > 1 {
            let mid = low.number + (high.number - low.number) / 2;
            let probe = self.block_by_number(mid).await?;
            if probe.timestamp <= timestamp {
                low = probe;
            } else {
                high = probe;
            }
        }
        Ok(low)
    }
}

fn parse_quantity(value: &serde_json::Value) -> Result<u64, RpcError> {
    let text = value
        .as_str()
        .ok_or_else(|| RpcError::Malformed("quantity is not a string".into()))?;
    u64::from_str_radix(text.trim_start_matches("0x"), 16)
        .map_err(|error| RpcError::Malformed(format!("quantity {text}: {error}")))
}

/// One decoded log, reduced to what balance reconstruction needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub block_number: u64,
    pub log_index: u32,
    pub topics: Vec<[u8; 32]>,
    pub data: Vec<u8>,
}

fn parse_log(value: &serde_json::Value) -> Result<LogEntry, RpcError> {
    let block_number = parse_quantity(
        value
            .get("blockNumber")
            .ok_or_else(|| RpcError::Malformed("log has no blockNumber".into()))?,
    )?;
    let log_index = u32::try_from(parse_quantity(
        value
            .get("logIndex")
            .ok_or_else(|| RpcError::Malformed("log has no logIndex".into()))?,
    )?)
    .map_err(|_| RpcError::Malformed("log index out of range".into()))?;

    let topics = value
        .get("topics")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| RpcError::Malformed("log has no topics".into()))?
        .iter()
        .map(|topic| {
            let text = topic
                .as_str()
                .ok_or_else(|| RpcError::Malformed("topic is not a string".into()))?;
            let bytes = hex::decode(text.trim_start_matches("0x"))
                .map_err(|error| RpcError::Malformed(format!("topic: {error}")))?;
            <[u8; 32]>::try_from(bytes.as_slice())
                .map_err(|_| RpcError::Malformed("topic is not 32 bytes".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let data = value
        .get("data")
        .and_then(serde_json::Value::as_str)
        .map(|text| hex::decode(text.trim_start_matches("0x")))
        .transpose()
        .map_err(|error| RpcError::Malformed(format!("log data: {error}")))?
        .unwrap_or_default();

    Ok(LogEntry {
        block_number,
        log_index,
        topics,
        data,
    })
}

/// Left-pad an address into a 32-byte ABI word.
#[must_use]
pub fn abi_address(address: Address) -> [u8; 32] {
    let mut word = [0u8; 32];
    word[12..].copy_from_slice(address.as_slice());
    word
}

/// Read a 32-byte word from ABI return data.
#[must_use]
pub fn abi_word(data: &[u8], index: usize) -> Option<[u8; 32]> {
    let start = index * 32;
    data.get(start..start + 32)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::address;

    #[test]
    fn addresses_are_left_padded_into_words() {
        let word = abi_address(address!("d93814273b33DD33B32cD345225CfB65DEB048Dd"));
        assert_eq!(&word[..12], &[0u8; 12]);
        assert_eq!(
            hex::encode(&word[12..]),
            "d93814273b33dd33b32cd345225cfb65deb048dd"
        );
    }

    #[test]
    fn words_are_read_by_index_and_bounds_checked() {
        let data = [[1u8; 32], [2u8; 32]].concat();
        assert_eq!(abi_word(&data, 0), Some([1u8; 32]));
        assert_eq!(abi_word(&data, 1), Some([2u8; 32]));
        assert_eq!(abi_word(&data, 2), None);
        assert_eq!(abi_word(&data[..40], 1), None);
    }

    #[test]
    fn quantities_parse_from_hex_strings() {
        assert_eq!(parse_quantity(&serde_json::json!("0x10")).expect("q"), 16);
        assert!(parse_quantity(&serde_json::json!(16)).is_err());
    }
}
