//! The hand-labelled evaluation set.

use std::collections::BTreeMap;
use std::path::Path;

use paralens_findings::{Family, Subject};
use serde::{Deserialize, Serialize};

/// One hand label. Stored as one JSON object per line in `eval/labels/*.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub chain_id: u64,
    pub address: alloy_primitives::Address,
    pub family: Family,
    /// Who labelled it (a handle, not an email).
    pub labeller: String,
    /// How the labeller knows: verified source, a transaction showing the
    /// behaviour, a public incident report. Required.
    pub note: String,
}

impl Label {
    #[must_use]
    pub fn subject(&self) -> Subject {
        Subject {
            chain_id: self.chain_id,
            address: self.address,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LabelError {
    #[error("{path}:{line}: {source}")]
    Parse {
        path: String,
        line: usize,
        source: serde_json::Error,
    },
    #[error("{path}:{line}: label has an empty {field}")]
    Empty {
        path: String,
        line: usize,
        field: &'static str,
    },
    #[error("{path}:{line}: chain {chain_id} address {address} is already labelled at {first}")]
    Duplicate {
        path: String,
        line: usize,
        chain_id: u64,
        address: alloy_primitives::Address,
        first: String,
    },
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

/// Parse labels from JSONL text. Blank lines and lines starting with `//` are
/// skipped. `origin` names the source in errors.
///
/// # Errors
/// Bad JSON, unknown fields or families, and empty labeller or note.
pub fn parse(text: &str, origin: &str) -> Result<Vec<(usize, Label)>, LabelError> {
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let label: Label = serde_json::from_str(trimmed).map_err(|source| LabelError::Parse {
            path: origin.into(),
            line,
            source,
        })?;
        for (field, value) in [("labeller", &label.labeller), ("note", &label.note)] {
            if value.trim().is_empty() {
                return Err(LabelError::Empty {
                    path: origin.into(),
                    line,
                    field,
                });
            }
        }
        out.push((line, label));
    }
    Ok(out)
}

/// Load every `*.jsonl` file in `dir`, in file-name order. A subject may be
/// labelled only once across the whole set. A missing directory is an empty
/// set.
///
/// # Errors
/// I/O failures, parse errors and duplicate subjects.
pub fn load_dir(dir: &Path) -> Result<Vec<Label>, LabelError> {
    let io = |source| LabelError::Io {
        path: dir.display().to_string(),
        source,
    };
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();

    let mut seen: BTreeMap<Subject, String> = BTreeMap::new();
    let mut labels = Vec::new();
    for file in files {
        let origin = file.display().to_string();
        let text = std::fs::read_to_string(&file).map_err(|source| LabelError::Io {
            path: origin.clone(),
            source,
        })?;
        for (line, label) in parse(&text, &origin)? {
            let here = format!("{origin}:{line}");
            if let Some(first) = seen.insert(label.subject(), here) {
                return Err(LabelError::Duplicate {
                    path: origin,
                    line,
                    chain_id: label.chain_id,
                    address: label.address,
                    first,
                });
            }
            labels.push(label);
        }
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"chain_id":1,"address":"0x00000000000000000000000000000000000000aa","family":"erc20_token","labeller":"praveen","note":"verified source on the explorer"}"#;

    #[test]
    fn parses_and_skips_comments() {
        let text = format!("// header\n\n{GOOD}\n");
        let labels = parse(&text, "t").unwrap();
        assert_eq!(labels.len(), 1);
        assert_eq!(labels[0].0, 3);
        assert_eq!(labels[0].1.family, Family::Erc20Token);
    }

    #[test]
    fn a_label_must_say_how_it_is_known() {
        let text = GOOD.replace("verified source on the explorer", " ");
        let err = parse(&text, "t").unwrap_err();
        assert!(err.to_string().contains("empty note"), "{err}");
    }

    #[test]
    fn rejects_unknown_families_and_fields() {
        assert!(parse(&GOOD.replace("erc20_token", "criminal"), "t").is_err());
        assert!(parse(&GOOD.replace("\"note\"", "\"comment\""), "t").is_err());
    }

    #[test]
    fn a_subject_is_labelled_once() {
        let dir = std::env::temp_dir().join(format!("paralens-eval-dup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jsonl"), GOOD).unwrap();
        std::fs::write(dir.join("b.jsonl"), GOOD).unwrap();
        let err = load_dir(&dir).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(err, LabelError::Duplicate { .. }), "{err}");
    }

    #[test]
    fn a_missing_directory_is_an_empty_set() {
        assert!(load_dir(Path::new("/nonexistent/paralens/labels"))
            .unwrap()
            .is_empty());
    }
}
