//! Import tx hashes and block height from a `fetch_wallet` CSV report.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

/// Resolve `--from-report <dir>` to the CSV path (`wallet_report.csv` inside a dir).
#[must_use]
pub fn resolve_wallet_report_path(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.join("wallet_report.csv")
    } else {
        path.to_path_buf()
    }
}

/// Read `(tx_hashes, max_block)` from a wallet report CSV.
///
/// The v4 report schema always places `date`, `block`, and `tx_hash` in the
/// first three comma-separated fields (never quoted), so we can parse them without
/// a full RFC-4180 CSV reader.
pub fn load_wallet_report_csv(path: &Path) -> Result<(Vec<String>, u64)> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("read wallet report {}", path.display()))?;
    let mut lines = content.lines();
    let header = lines.next().context("wallet report CSV is empty")?;
    if !header.starts_with("date,block,tx_hash") {
        bail!(
            "unexpected wallet report header (want date,block,tx_hash,...): {}",
            header.split(',').take(3).collect::<Vec<_>>().join(",")
        );
    }

    let mut hashes = Vec::new();
    let mut max_block = 0u64;
    for (row, line) in lines.enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.splitn(4, ',').collect();
        if parts.len() < 3 {
            bail!("wallet report row {}: expected date,block,tx_hash", row + 2);
        }
        let block: u64 = parts[1]
            .parse()
            .with_context(|| format!("wallet report row {}: bad block `{}`", row + 2, parts[1]))?;
        let hash = parts[2].trim();
        if !hash.starts_with("0x") || hash.len() != 66 {
            bail!(
                "wallet report row {}: expected 32-byte tx hash, got `{hash}`",
                row + 2
            );
        }
        max_block = max_block.max(block);
        hashes.push(hash.to_string());
    }
    if hashes.is_empty() {
        bail!("wallet report {} has no data rows", path.display());
    }
    Ok((hashes, max_block))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_hashes_and_max_block_from_v4_prefix_columns() {
        let dir = std::env::temp_dir().join("paralens_wallet_report_test.csv");
        std::fs::write(
            &dir,
            "date,block,tx_hash,category,subcategory\n\
             2026-07-01,25436482,0xed7494f2a04760cead600a4faa6d2926ea386550083ecf6b0d85a7d87a68e592,Transfer,SimpleTransfer\n\
             2026-06-30,25431928,0x34e2c1578625df97c83b9238d98c9b779f8af4732e3da70549f36bd2f8d3e6fa,Transfer,SimpleTransfer\n",
        )
        .unwrap();
        let (hashes, block) = load_wallet_report_csv(&dir).unwrap();
        assert_eq!(hashes.len(), 2);
        assert_eq!(block, 25_436_482);
        assert!(hashes[0].starts_with("0xed7494"));
        let _ = std::fs::remove_file(dir);
    }
}
