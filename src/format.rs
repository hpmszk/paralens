//! Shared formatting utilities for readable output.

use serde::Serialize;

/// Serializes any value to pretty-printed JSON (2-space indent, trailing newline).
/// Use for human-readable stdout, logs, or debugging. Reusable for any `Serialize` type.
///
/// # Example
/// ```
/// use paralens::pretty_json;
/// use serde_json::json;
///
/// let value = json!({ "hash": "0xabc", "classes": [] });
/// let s = pretty_json(&value).unwrap();
/// assert!(s.contains('\n'));
/// println!("{}", s);
/// ```
pub fn pretty_json<T: Serialize>(value: &T) -> serde_json::Result<String> {
    serde_json::to_string_pretty(value).map(|s| s + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_pretty_json_adds_newline() {
        let v = json!({ "a": 1 });
        let s = pretty_json(&v).unwrap();
        assert!(s.ends_with('\n'));
        assert!(s.contains('\n'));
    }

    #[test]
    fn test_pretty_json_roundtrip() {
        let v = json!({ "hash": "0xabc", "classes": [{"cbc": "X", "proof": {}}] });
        let s = pretty_json(&v).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(parsed, v);
    }
}
