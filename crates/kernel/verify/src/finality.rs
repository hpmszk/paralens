//! Whether a measurement may still move.

/// Whether a measurement's window is closed.
///
/// Sealed into artifacts as `"final"` / `"provisional"`; the variant order is
/// part of every hash that sorts by it, so never reorder.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Finality {
    /// The window has closed and observations cover it.
    Final,
    /// The window stops short of its declared end; figures will move.
    Provisional,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_snake_case() {
        assert_eq!(
            serde_json::to_string(&Finality::Final).unwrap(),
            "\"final\""
        );
        assert_eq!(
            serde_json::to_string(&Finality::Provisional).unwrap(),
            "\"provisional\""
        );
    }
}
