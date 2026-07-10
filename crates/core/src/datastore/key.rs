//! Stable cache keys (content-addressed request ids, path segments).

use alloy_primitives::B256;
use blake3::Hasher;
use serde_json::Value;

/// 16-byte hex id derived from `parts` (blake3).
pub fn hash_id(parts: &[&[u8]]) -> String {
    let mut hasher = Hasher::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().to_hex()[..32].to_string()
}

pub fn rpc_request_id(endpoint_id: &str, method: &str, params: &Value) -> String {
    let params_canon = canonical_json(params);
    hash_id(&[
        endpoint_id.as_bytes(),
        b"|",
        method.as_bytes(),
        b"|",
        &params_canon,
    ])
}

pub fn endpoint_id(url: &str) -> String {
    hash_id(&[url.as_bytes()])
}

pub fn hypersync_wallet_query_id(
    endpoint_id: &str,
    address: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
    reverse: bool,
) -> String {
    hypersync_wallet_kind_query_id(
        endpoint_id,
        "wallet_index",
        address,
        from_block,
        to_block_excl,
        reverse,
    )
}

/// Query id namespaced by `kind`, so chunk caches of differently-shaped
/// queries (index-only vs deep-activity) can never collide and be silently
/// misread as one another.
pub fn hypersync_wallet_kind_query_id(
    endpoint_id: &str,
    kind: &str,
    address: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
    reverse: bool,
) -> String {
    let to = to_block_excl
        .map(|b| b.to_string())
        .unwrap_or_else(|| "tip".to_string());
    hash_id(&[
        endpoint_id.as_bytes(),
        b"|",
        kind.as_bytes(),
        b"|",
        address.as_bytes(),
        b"|",
        from_block.to_string().as_bytes(),
        b"|",
        to.as_bytes(),
        b"|",
        &[u8::from(reverse)],
    ])
}

pub fn trace_file_name(tx_hash: B256) -> String {
    format!("{tx_hash:#x}")
        .trim_start_matches("0x")
        .to_ascii_lowercase()
}

fn canonical_json(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}
