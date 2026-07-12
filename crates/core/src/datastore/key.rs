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

/// Query id for a **chain-scoped** (whole-block, address-free) HyperSync stream.
/// Mirrors [`hypersync_wallet_kind_query_id`] but drops the address term, so the
/// key is fully determined by `(endpoint, kind, block range)`. Kept in a distinct
/// `kind` namespace from wallet queries so chain chunks and wallet chunks can
/// never be misread as one another even under a shared path root.
pub fn hypersync_chain_query_id(
    endpoint_id: &str,
    kind: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> String {
    let to = to_block_excl
        .map(|b| b.to_string())
        .unwrap_or_else(|| "tip".to_string());
    hash_id(&[
        endpoint_id.as_bytes(),
        b"|",
        kind.as_bytes(),
        b"|",
        from_block.to_string().as_bytes(),
        b"|",
        to.as_bytes(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_query_id_is_deterministic_and_address_free() {
        let a = hypersync_chain_query_id("ep", "chain_enrichment", 100, Some(200));
        let b = hypersync_chain_query_id("ep", "chain_enrichment", 100, Some(200));
        assert_eq!(a, b, "same inputs must yield the same id");

        // Distinct block ranges → distinct ids.
        let c = hypersync_chain_query_id("ep", "chain_enrichment", 100, Some(300));
        assert_ne!(a, c);

        // `to = tip` (None) is its own key, not conflated with any numeric bound.
        let tip = hypersync_chain_query_id("ep", "chain_enrichment", 100, None);
        assert_ne!(a, tip);
    }

    #[test]
    fn chain_and_wallet_ids_never_collide() {
        // A chain (address-free) id and a wallet id over the same range and kind
        // must be different keys, so chunk caches can never be misread.
        let chain = hypersync_chain_query_id("ep", "chain_enrichment", 100, Some(200));
        let wallet = hypersync_wallet_kind_query_id(
            "ep",
            "chain_enrichment",
            "0xabc",
            100,
            Some(200),
            false,
        );
        assert_ne!(chain, wallet);
    }
}
