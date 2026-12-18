use alloy_primitives::{Address, B256, U256};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcEnvelope<T> {
    Envelope {
        jsonrpc: Option<String>,
        id: Option<serde_json::Value>,
        result: T,
    },
    Result(T),
}

impl<T> JsonRpcEnvelope<T> {
    pub fn into_result(self) -> T {
        match self {
            Self::Envelope { result, .. } | Self::Result(result) => result,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcCallFrame {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(deserialize_with = "de_address_hex")]
    pub from: Address,
    #[serde(default, deserialize_with = "de_opt_address_hex")]
    pub to: Option<Address>,
    #[serde(default, deserialize_with = "de_opt_u256_hex")]
    pub value: Option<U256>,
    #[serde(default, deserialize_with = "de_u256_hex")]
    pub gas: U256,
    #[serde(default, rename = "gasUsed", deserialize_with = "de_u256_hex")]
    pub gas_used: U256,
    #[serde(default, deserialize_with = "de_bytes_hex")]
    pub input: Vec<u8>,
    #[serde(default, deserialize_with = "de_bytes_hex")]
    pub output: Vec<u8>,
    pub error: Option<String>,
    #[serde(default)]
    pub revert_reason: Option<String>,
    #[serde(default)]
    pub calls: Vec<RpcCallFrame>,
    #[serde(default)]
    pub logs: Vec<RpcCallFrameLog>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RpcCallFrameLog {
    #[serde(deserialize_with = "de_address_hex")]
    pub address: Address,
    #[serde(deserialize_with = "de_b256_vec_hex")]
    pub topics: Vec<B256>,
    #[serde(deserialize_with = "de_bytes_hex")]
    pub data: Vec<u8>,
    #[serde(deserialize_with = "de_u32_hex")]
    pub index: u32,
    /// Child-call index where the log was emitted. QuickNode sometimes omits this field;
    /// missing values default to [`u32::MAX`] so attribution keeps them on the current frame.
    #[serde(
        default = "default_missing_log_position",
        deserialize_with = "de_log_position"
    )]
    pub position: u32,
}

fn default_missing_log_position() -> u32 {
    u32::MAX
}

fn de_log_position<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(u32::MAX),
        Some(value) => match value {
            serde_json::Value::String(value) => parse_u32_hex(&value).map_err(D::Error::custom),
            serde_json::Value::Number(value) => value
                .as_u64()
                .map(|value| value.min(u32::MAX as u64) as u32)
                .ok_or_else(|| D::Error::custom("expected unsigned u32-compatible number")),
            value => Err(D::Error::custom(format!(
                "expected hex string or number, got {value}"
            ))),
        },
    }
}

pub(crate) fn de_u256_hex<'de, D>(deserializer: D) -> Result<U256, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(U256::ZERO),
        Some(value) => parse_u256_value(&value)
            .map(|value| value.unwrap_or(U256::ZERO))
            .map_err(D::Error::custom),
    }
}

pub(crate) fn de_opt_u256_hex<'de, D>(deserializer: D) -> Result<Option<U256>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => parse_u256_value(&value).map_err(D::Error::custom),
    }
}

pub(crate) fn de_u32_hex<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(value) => parse_u32_hex(&value).map_err(D::Error::custom),
        serde_json::Value::Number(value) => value
            .as_u64()
            .map(|value| value.min(u32::MAX as u64) as u32)
            .ok_or_else(|| D::Error::custom("expected unsigned u32-compatible number")),
        value => Err(D::Error::custom(format!(
            "expected hex string or number, got {value}"
        ))),
    }
}

fn parse_u32_hex(value: &str) -> Result<u32, String> {
    let raw = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    u32::from_str_radix(if raw.is_empty() { "0" } else { raw }, 16).map_err(|e| e.to_string())
}

fn parse_u256_value(value: &serde_json::Value) -> Result<Option<U256>, String> {
    match value {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(value) => parse_u256_hex(value).map(Some),
        serde_json::Value::Number(value) => {
            let value = value
                .as_u64()
                .ok_or_else(|| "expected unsigned u256-compatible number".to_string())?;
            Ok(Some(U256::from(value)))
        }
        value => Err(format!("expected hex string or number, got {value}")),
    }
}

pub(crate) fn parse_u256_hex(value: &str) -> Result<U256, String> {
    let raw = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    let raw = if raw.is_empty() { "0" } else { raw };
    let mut bytes = hex::decode(if raw.len() % 2 == 0 {
        raw.to_string()
    } else {
        format!("0{raw}")
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() > 32 {
        bytes = bytes[bytes.len() - 32..].to_vec();
    }
    Ok(U256::from_be_slice(&bytes))
}

fn de_address_hex<'de, D>(deserializer: D) -> Result<Address, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    let bytes = parse_hex_bytes(&value).map_err(D::Error::custom)?;
    if bytes.len() != 20 {
        return Err(D::Error::custom(format!(
            "expected 20-byte address, got {} bytes",
            bytes.len()
        )));
    }
    Ok(Address::from_slice(&bytes))
}

fn de_opt_address_hex<'de, D>(deserializer: D) -> Result<Option<Address>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    value
        .as_deref()
        .map(|value| {
            let bytes = parse_hex_bytes(value).map_err(D::Error::custom)?;
            if bytes.len() != 20 {
                return Err(D::Error::custom(format!(
                    "expected 20-byte address, got {} bytes",
                    bytes.len()
                )));
            }
            Ok(Address::from_slice(&bytes))
        })
        .transpose()
}

fn de_bytes_hex<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    value
        .as_deref()
        .map(parse_hex_bytes)
        .transpose()
        .map_err(D::Error::custom)
        .map(|value| value.unwrap_or_default())
}

fn de_b256_vec_hex<'de, D>(deserializer: D) -> Result<Vec<B256>, D::Error>
where
    D: Deserializer<'de>,
{
    let values = Vec::<String>::deserialize(deserializer)?;
    values
        .iter()
        .map(|value| {
            let bytes = parse_hex_bytes(value).map_err(D::Error::custom)?;
            if bytes.len() != 32 {
                return Err(D::Error::custom(format!(
                    "expected 32-byte topic, got {} bytes",
                    bytes.len()
                )));
            }
            Ok(B256::from_slice(&bytes))
        })
        .collect()
}

fn parse_hex_bytes(value: &str) -> Result<Vec<u8>, String> {
    let raw = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    hex::decode(if raw.len().is_multiple_of(2) {
        raw.to_string()
    } else {
        format!("0{raw}")
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_frame_log_defaults_missing_position_to_max() {
        let raw = r#"{
            "address": "0x87870bca3f3fd6335c3f4ce8392d69350b4fa4e2",
            "data": "0x",
            "index": "0x1",
            "topics": ["0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
        }"#;
        let log: RpcCallFrameLog = serde_json::from_str(raw).expect("deserialize log");
        assert_eq!(log.position, u32::MAX);
    }

    #[test]
    fn call_frame_log_parses_present_position() {
        let raw = r#"{
            "address": "0x87870bca3f3fd6335c3f4ce8392d69350b4fa4e2",
            "data": "0x",
            "index": "0x1",
            "position": "0x2",
            "topics": ["0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
        }"#;
        let log: RpcCallFrameLog = serde_json::from_str(raw).expect("deserialize log");
        assert_eq!(log.position, 2);
    }
}
