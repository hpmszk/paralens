use paralens::db::Database;
use paralens::repositories::KnownAddressRepository;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init().unwrap();
    let db = Database::new(None).await?;
    KnownAddressRepository::ingest(db.pool(), 1).await?;
    println!("Seeded known addresses for chain_id 1");
    Ok(())
}
