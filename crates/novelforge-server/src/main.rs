mod app;
mod routes;
mod ws;

use std::net::SocketAddr;

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("novelforge_server=info,tower_http=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    let listener = tokio::net::TcpListener::bind(addr).await?;

    tracing::info!("listening on {addr}");
    axum::serve(listener, app::app().await?).await?;

    Ok(())
}
