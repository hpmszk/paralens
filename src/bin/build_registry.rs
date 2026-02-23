//! Build canonical address registry from legacy export CSV.
//!
//! Reads an export file (Address, Name Tag, Balance, …), infers category from name tag
//! via the same rules as Layer 6, and writes:
//! - `registry.csv` — address,name_tag,category (canonical for Layer 6)
//! - optionally `by_category/<Category>.csv` — same columns, filtered by category
//!
//! Usage:
//!   cargo run --bin build_registry [-- <export.csv> [--by-category]]
//! Default export path: src/address_labels/export-accounts-1769925711515.csv

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use hex::FromHex;
use paralens::{infer_category_from_name_tag, AddressCategory};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (export_path, by_category) = parse_args(&args);

    let export_path = Path::new(&export_path);
    let out_dir = export_path.parent().unwrap_or(Path::new("."));
    let registry_path = out_dir.join("registry.csv");

    let f = BufReader::new(File::open(export_path)?);
    let mut lines = f.lines();

    // Header: Address,Name Tag,Balance,Percentage,Txn Count
    let header = lines
        .next()
        .transpose()?
        .unwrap_or_else(|| "Address,Name Tag,Balance,Percentage,Txn Count".to_string());
    if !header.to_lowercase().contains("address") || !header.to_lowercase().contains("name") {
        anyhow::bail!("Expected export CSV with 'Address' and 'Name Tag' columns");
    }

    let mut rows: Vec<(String, String, AddressCategory)> = Vec::new();
    for line in lines {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Parse CSV line: "0x...","Name Tag","...","...","..."
        let (address, name_tag) = parse_export_line(line)?;
        let category = infer_category_from_name_tag(&name_tag);
        rows.push((address, name_tag, category));
    }

    // Write canonical registry.csv
    let mut out = BufWriter::new(File::create(&registry_path)?);
    writeln!(out, "address,name_tag,category")?;
    for (addr, name_tag, cat) in &rows {
        let cat_str = category_to_registry_str(*cat);
        writeln!(out, "{},{},{}", addr, escape_csv(name_tag), cat_str)?;
    }
    out.flush()?;
    println!("Wrote {} ({} rows)", registry_path.display(), rows.len());

    if by_category {
        let by_cat_dir = out_dir.join("by_category");
        std::fs::create_dir_all(&by_cat_dir)?;
        let mut by_cat: std::collections::HashMap<AddressCategory, Vec<(String, String)>> =
            std::collections::HashMap::new();
        for (addr, name_tag, cat) in &rows {
            by_cat
                .entry(*cat)
                .or_default()
                .push((addr.clone(), name_tag.clone()));
        }
        for (cat, entries) in by_cat {
            let n = entries.len();
            let name = format!("{}.csv", category_to_registry_str(cat));
            let path = by_cat_dir.join(&name);
            let mut f = BufWriter::new(File::create(&path)?);
            writeln!(f, "address,name_tag,category")?;
            let cat_str = category_to_registry_str(cat);
            for (addr, name_tag) in entries {
                writeln!(f, "{},{},{}", addr, escape_csv(&name_tag), cat_str)?;
            }
            f.flush()?;
            println!("  by_category/{} ({} rows)", name, n);
        }
    }

    Ok(())
}

fn parse_args(args: &[String]) -> (String, bool) {
    let mut export_path = "src/address_labels/export-accounts-1769925711515.csv".to_string();
    let mut by_category = false;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--by-category" {
            by_category = true;
        } else if !args[i].starts_with('-') {
            export_path = args[i].clone();
        }
        i += 1;
    }
    (export_path, by_category)
}

/// Parse one export line; return (address, name_tag). Address must be valid 0x-prefixed hex.
fn parse_export_line(line: &str) -> anyhow::Result<(String, String)> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                fields.push(cur.trim().trim_matches('"').to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    fields.push(cur.trim().trim_matches('"').to_string());
    let address = fields.get(0).map(|s| s.trim().to_string()).unwrap_or_default();
    let name_tag = fields.get(1).cloned().unwrap_or_default();
    let _: [u8; 20] = <[u8; 20]>::from_hex(address.trim_start_matches("0x"))
        .map_err(|_| anyhow::anyhow!("invalid address: {}", address))?;
    Ok((address, name_tag))
}

fn category_to_registry_str(c: AddressCategory) -> &'static str {
    match c {
        AddressCategory::Exchange => "Exchange",
        AddressCategory::Custodian => "Custodian",
        AddressCategory::Treasury => "Treasury",
        AddressCategory::Governance => "Governance",
        AddressCategory::MEVBot => "MEVBot",
        AddressCategory::KnownBot => "KnownBot",
        AddressCategory::DexPool => "DexPool",
        AddressCategory::LendingProtocol => "LendingProtocol",
        AddressCategory::BridgeContract => "BridgeContract",
        AddressCategory::StakingContract => "StakingContract",
        AddressCategory::TokenContract => "TokenContract",
        AddressCategory::Multisig => "Multisig",
        AddressCategory::SmartWallet => "SmartWallet",
        AddressCategory::Infrastructure => "Infrastructure",
        AddressCategory::Unknown => "Unknown",
    }
}

fn escape_csv(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
