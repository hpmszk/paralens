//! Chain identity — invariant I10.
//!
//! A measurement is read only from the chain it is about, and only from an
//! endpoint that *reports* that chain. A declared chain id is configuration; a
//! chain id the node returns from `eth_chainId` is a measurement. Comparing two
//! declarations proves nothing, which is how a live Base campaign was once
//! measured against Ethereum: only a non-colliding market id made it fail safe.
//!
//! The kernel owns the comparison so every product refuses in the same words.
//! Asking the node is the caller's job, since the kernel does no I/O.

/// The endpoint serves a different chain from the one it was configured as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "endpoint serves chain {reported} but was configured as chain {declared}; \
     refusing to read it as chain {declared}"
)]
pub struct ChainMismatch {
    pub declared: u64,
    pub reported: u64,
}

/// Check the chain an endpoint reports against the chain it was declared as.
///
/// # Errors
/// [`ChainMismatch`] when they differ.
pub fn check_reported_chain(declared: u64, reported: u64) -> Result<(), ChainMismatch> {
    if declared == reported {
        Ok(())
    } else {
        Err(ChainMismatch { declared, reported })
    }
}

/// Parse an `eth_chainId` result (`"0x2105"`) into a chain id.
///
/// # Errors
/// Returns the unparseable text.
pub fn parse_chain_id_hex(text: &str) -> Result<u64, String> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .ok_or_else(|| text.to_string())?;
    u64::from_str_radix(digits, 16).map_err(|_| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_chains_pass_and_mismatches_name_both() {
        assert!(check_reported_chain(8453, 8453).is_ok());
        let error = check_reported_chain(8453, 1).unwrap_err();
        assert_eq!(
            error,
            ChainMismatch {
                declared: 8453,
                reported: 1
            }
        );
        let text = error.to_string();
        assert!(
            text.contains("serves chain 1") && text.contains("chain 8453"),
            "{text}"
        );
    }

    #[test]
    fn parses_eth_chain_id_results() {
        assert_eq!(parse_chain_id_hex("0x1"), Ok(1));
        assert_eq!(parse_chain_id_hex("0x2105"), Ok(8453));
        assert!(parse_chain_id_hex("8453").is_err());
        assert!(parse_chain_id_hex("0xzz").is_err());
    }
}
