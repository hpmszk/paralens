//! On-disk formats of the evaluation set: stored bytecode and the baseline.

use std::path::{Path, PathBuf};

use alloy_primitives::{keccak256, Address, B256};
use anyhow::{bail, Context, Result};
use paralens_eval::Baseline;
use paralens_findings::Subject;
use serde::{Deserialize, Serialize};

/// Runtime code read at a known block: `<dir>/<chain_id>/<address>.json`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredCode {
    pub chain_id: u64,
    pub address: Address,
    pub block: u64,
    /// keccak-256 of `code`, checked on read.
    pub code_hash: B256,
    /// `0x`-prefixed runtime code.
    pub code: String,
}

impl StoredCode {
    pub fn new(chain_id: u64, address: Address, block: u64, code: &[u8]) -> Self {
        Self {
            chain_id,
            address,
            block,
            code_hash: keccak256(code),
            code: format!("0x{}", hex::encode(code)),
        }
    }

    pub fn path(dir: &Path, subject: Subject) -> PathBuf {
        dir.join(subject.chain_id.to_string())
            .join(format!("{:#x}.json", subject.address))
    }

    /// The code bytes, after checking them against the recorded hash.
    pub fn code(&self) -> Result<Vec<u8>> {
        let code = paralens_bytecode::parse_hex(&self.code).context("stored code is not hex")?;
        if keccak256(&code) != self.code_hash {
            bail!(
                "stored code for {} does not match its code_hash",
                self.address
            );
        }
        Ok(code)
    }

    pub fn read(dir: &Path, subject: Subject) -> Result<Self> {
        let path = Self::path(dir, subject);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let stored: Self =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        if stored.chain_id != subject.chain_id || stored.address != subject.address {
            bail!("{} holds code for a different contract", path.display());
        }
        Ok(stored)
    }

    pub fn write(&self, dir: &Path) -> Result<PathBuf> {
        let path = Self::path(
            dir,
            Subject {
                chain_id: self.chain_id,
                address: self.address,
            },
        );
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(self)? + "\n")
            .with_context(|| format!("writing {}", path.display()))?;
        Ok(path)
    }
}

/// A missing baseline file means no approved version yet.
pub fn read_baseline(path: &Path) -> Result<Baseline> {
    if !path.exists() {
        return Ok(Baseline::default());
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn write_baseline(path: &Path, baseline: &Baseline) -> Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(baseline)? + "\n")
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_checks_the_hash() {
        let dir = std::env::temp_dir().join(format!("paralens-store-{}", std::process::id()));
        let address = Address::with_last_byte(7);
        let stored = StoredCode::new(1, address, 100, &[0x60, 0x00]);
        stored.write(&dir).unwrap();
        let subject = Subject {
            chain_id: 1,
            address,
        };
        let back = StoredCode::read(&dir, subject).unwrap();
        assert_eq!(back.code().unwrap(), vec![0x60, 0x00]);

        let tampered = StoredCode {
            code: "0x6001".into(),
            ..back
        };
        assert!(tampered.code().is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_baseline_is_empty() {
        let b = read_baseline(Path::new("/nonexistent/baseline.json")).unwrap();
        assert!(b.predictions.is_empty() && b.producer.is_none());
    }
}
