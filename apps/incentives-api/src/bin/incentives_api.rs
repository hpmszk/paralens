//! `incentives_api` — read-only HTTP API over stored incentive runs.
//! Everything lives in the library (`paralens_incentives_api`); see its docs.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "paralens_incentives_api=info,tower_http=warn".into()),
        )
        .init();

    let state = paralens_incentives_api::open_state().await?;
    paralens_incentives_api::serve(state).await
}
