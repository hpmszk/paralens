//! The CBOR metadata tail solc and Vyper append to runtime code.
//!
//! The last two bytes are the big-endian length of a CBOR map that precedes
//! them (IPFS or Swarm hash, compiler version). Two deployments of the same
//! source built with different metadata differ only here, so analysis that
//! groups contracts strips it first.

/// Runtime code split into executable part and metadata tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split<'a> {
    /// Code without the metadata tail (the whole code when none was found).
    pub code: &'a [u8],
    /// The CBOR map plus its 2-byte length suffix, when found.
    pub metadata: Option<&'a [u8]>,
}

/// Split off a trailing CBOR metadata map, if the code ends with one.
///
/// The check is conservative: the declared length must fit, and the bytes it
/// points at must open a small CBOR map (major type 5, 1 to 8 entries) whose
/// first key is a text string, the shape every solc and Vyper release emits.
#[must_use]
pub fn split(code: &[u8]) -> Split<'_> {
    let none = Split {
        code,
        metadata: None,
    };
    let Some(len_bytes) = code.len().checked_sub(2).map(|i| &code[i..]) else {
        return none;
    };
    let cbor_len = usize::from(u16::from_be_bytes([len_bytes[0], len_bytes[1]]));
    let Some(start) = code.len().checked_sub(cbor_len + 2) else {
        return none;
    };
    if cbor_len < 2 {
        return none;
    }
    let map_header = code[start];
    let first_key = code[start + 1];
    let is_small_map = (0xa1..=0xa8).contains(&map_header);
    let key_is_text = (0x60..=0x77).contains(&first_key);
    if !is_small_map || !key_is_text {
        return none;
    }
    Split {
        code: &code[..start],
        metadata: Some(&code[start..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A solc-shaped tail: {"ipfs": <34 bytes>, "solc": <3 bytes>}.
    fn tail() -> Vec<u8> {
        let mut cbor = vec![0xa2, 0x64];
        cbor.extend(b"ipfs");
        cbor.extend([0x58, 0x22]);
        cbor.extend([0x12; 34]);
        cbor.push(0x64);
        cbor.extend(b"solc");
        cbor.extend([0x43, 0x00, 0x08, 0x1c]);
        let len = u16::try_from(cbor.len()).unwrap();
        cbor.extend(len.to_be_bytes());
        cbor
    }

    #[test]
    fn strips_a_solc_tail() {
        let body = [0x60, 0x80, 0x60, 0x40, 0x52, 0xfe];
        let mut code = body.to_vec();
        code.extend(tail());
        let split = split(&code);
        assert_eq!(split.code, body);
        assert_eq!(split.metadata.unwrap(), tail().as_slice());
    }

    #[test]
    fn leaves_code_without_a_tail_alone() {
        let code = [0x60, 0x80, 0x60, 0x40, 0x52, 0x00, 0x05];
        assert_eq!(split(&code).metadata, None);
        assert_eq!(split(&code).code, code);
    }

    #[test]
    fn handles_short_and_empty_code() {
        assert_eq!(split(&[]).metadata, None);
        assert_eq!(split(&[0x00]).metadata, None);
        assert_eq!(split(&[0x00, 0x00]).metadata, None);
    }
}
