//! API server: Axum read-only API (Purpose §16–17).
//! Run with: cargo run --bin api_server

use paralens::api::router;
use std::net::SocketAddr;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init().unwrap();
    let port: u16 = std::env::var("API_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let app = router();
    let listener = TcpListener::bind(addr).await?;
    println!("API listening on http://{}", addr);
    axum::serve(listener, app).await?;
    Ok(())
}
