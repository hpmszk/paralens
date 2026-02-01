#[path = "lib/api/mod.rs"]
pub mod api;
#[path = "lib/db/mod.rs"]
pub mod db;
#[path = "lib/engine/mod.rs"]
pub mod engine;
#[path = "lib/kafka/mod.rs"]
pub mod kafka;
#[path = "lib/models.rs"]
pub mod models;
#[path = "lib/normalize/mod.rs"]
pub mod normalize;
#[path = "lib/registry/mod.rs"]
pub mod registry;
#[path = "lib/repositories.rs"]
pub mod repositories;

pub mod ingest;

pub use db::prelude;
pub use db::{Database, DbConfig, PgPool};
