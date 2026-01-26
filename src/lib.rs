//! Envio RS - Production-ready database library for Rust
//!
//! This library provides a clean, easy-to-use interface for PostgreSQL database operations
//! using SQLx. It includes connection pooling, migrations, health checks, and more.
//!
//! # Quick Start
//!
//! ```no_run
//! use envio_rs::db::Database;
//!
//! # async fn example() -> anyhow::Result<()> {
//! // Create database connection (uses env vars or defaults)
//! let db = Database::new(None).await?;
//!
//! // Run migrations
//! db.migrate().await?;
//!
//! // Health check
//! db.health_check().await?;
//!
//! // Use the pool for queries
//! let pool = db.pool();
//! sqlx::query("SELECT 1").execute(pool).await?;
//! # Ok(())
//! # }
//! ```
//!
//! # Using the Prelude
//!
//! For convenience, you can import the prelude:
//!
//! ```no_run
//! use envio_rs::db::prelude::*;
//!
//! # async fn example() -> anyhow::Result<()> {
//! let db = Database::new(None).await?;
//! # Ok(())
//! # }
//! ```

/// Database module - connection pooling, migrations, and utilities
pub mod db;

/// Database models - type-safe structs for your schema
pub mod models;

/// Repository pattern - CRUD operations for your entities
pub mod repositories;

/// Re-export commonly used types for convenience
pub use db::{Database, DbConfig, PgPool};
pub use db::prelude;

