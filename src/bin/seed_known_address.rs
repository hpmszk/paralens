//! Seed a known address into the registry. Example:
//!   cargo run --bin seed_known_address -- 10 0x94b008aa00579c1307b0ef2c499ad98a8ce58e58 "USDT Contract" erc20

use paralens::db::Database;
use paralens::repositories::KnownAddressRepository;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!(
            "Usage: {} <chain_id> <address> <label> <category>",
            args.get(0).unwrap_or(&"seed_known_address".to_owned())
        );
        eprintln!("  category: e.g. cex, dex, bridge, protocol, system");
        std::process::exit(1);
    }
    let chain_id: i32 = args[1].parse()?;
    let address = args[2].trim();
    let label = args[3].trim();
    let category = args[4].trim();
    let db = Database::new(None).await?;
    let pool = db.pool();
    let row =
        KnownAddressRepository::insert(pool, chain_id, address, Some(label), category).await?;
    println!(
        "Inserted known_address id={} chain_id={} address={}",
        row.id, row.chain_id, row.address
    );
    Ok(())
}
