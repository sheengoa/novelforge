mod app;
mod routes;
mod ws;

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("novelforge_server=info,tower_http=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let config = app::ServerConfig::from_env()?;
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;

    tracing::info!(
        env = config.environment.as_str(),
        addr = %config.bind_addr,
        "listening"
    );
    axum::serve(listener, app::app_with_config(&config).await?).await?;

    Ok(())
}
