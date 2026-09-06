mod app;
mod routes;
mod ws;

use tokio::signal;
use tracing_subscriber::EnvFilter;

use app::SHUTDOWN_REQUESTED;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(
            "novelforge_server=info,novelforge_engine=info,novelforge_store=info,tower_http=info",
        )
    });
    tracing_subscriber::fmt().with_env_filter(filter).init();

    app::load_dotenv();

    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}", loc.file(), loc.line()))
            .unwrap_or_default();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
            .unwrap_or("<non-string panic>");
        tracing::error!(
            location = %location,
            payload = %payload,
            "server panic — process will exit"
        );
        SHUTDOWN_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
    }));

    let config = app::ServerConfig::from_env()?;
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;

    tracing::info!(
        env = config.environment.as_str(),
        addr = %config.bind_addr,
        "listening"
    );

    let app = app::app_with_config(&config).await?;

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("server shut down gracefully");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install SIGINT handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            tracing::info!("SIGINT received, starting graceful shutdown");
        }
        _ = terminate => {
            tracing::info!("SIGTERM received, starting graceful shutdown");
        }
    }

    // 通知后台循环（worker/watchdog/WAL checkpoint）停止领取新任务。
    SHUTDOWN_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
}
