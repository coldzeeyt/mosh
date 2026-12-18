use std::net::SocketAddr;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn,sqlx=warn")))
        .init();
    let cfg = mosh_server::config::Config::from_env()?;
    mosh_server::id::set_worker(std::env::var("WORKER_ID").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
    let bind = cfg.bind.clone();
    let st = mosh_server::build_state(cfg).await?;
    let app = mosh_server::app(st);
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("mosh server listening on {bind}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
