// Script to clean/drop all sqlx migrations and reset database to clean state
// Usage: cargo run --bin clean_migrations [--delete-files]

use anyhow::Result;
use dotenv::dotenv;
use envio_rs::db::Database;
use std::env;
use std::fs;
use std::path::Path;

#[tokio::main]
async fn main() -> Result<()> {
    // Load environment variables
    dotenv().ok();
    
    // Check if we should delete migration files
    let delete_files = env::args().any(|arg| arg == "--delete-files" || arg == "-d");
    
    println!("Starting migration cleanup...");
    
    // Connect to database
    let db = Database::new(None).await?;
    let pool = db.pool();
    
    println!("Connected to database");
    
    // Drop all tables in correct order (respecting foreign key constraints)
    println!("Dropping tables...");
    
    // Drop tables in reverse dependency order
    sqlx::query("DROP TABLE IF EXISTS token_events CASCADE")
        .execute(pool)
        .await?;
    println!("  ✓ Dropped token_events");
    
    sqlx::query("DROP TABLE IF EXISTS blocks CASCADE")
        .execute(pool)
        .await?;
    println!("  ✓ Dropped blocks");
    
    sqlx::query("DROP TABLE IF EXISTS tokens CASCADE")
        .execute(pool)
        .await?;
    println!("  ✓ Dropped tokens");
    
    sqlx::query("DROP TABLE IF EXISTS chains CASCADE")
        .execute(pool)
        .await?;
    println!("  ✓ Dropped chains");
    
    // Drop sqlx migration tracking table
    sqlx::query("DROP TABLE IF EXISTS _sqlx_migrations CASCADE")
        .execute(pool)
        .await?;
    println!("  ✓ Dropped _sqlx_migrations");
    
    println!("✅ All tables dropped successfully!");
    
    // Optionally delete migration files
    if delete_files {
        println!("Deleting migration files...");
        let migrations_dir = Path::new("migrations");
        
        if migrations_dir.exists() {
            let entries = fs::read_dir(migrations_dir)?;
            let mut deleted_count = 0;
            
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                
                if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("sql") {
                    fs::remove_file(&path)?;
                    println!("  ✓ Deleted {}", path.display());
                    deleted_count += 1;
                }
            }
            
            println!("✅ Deleted {} migration file(s)", deleted_count);
        } else {
            println!("⚠️  Migrations directory not found");
        }
    } else {
    }
        
    Ok(())
}
