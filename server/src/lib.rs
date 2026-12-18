pub mod access;
pub mod auth;
pub mod config;
pub mod embeds;
pub mod error;
pub mod gateway;
pub mod id;
pub mod models;
pub mod perms;
pub mod ratelimit;
pub mod routes;
pub mod state;
pub mod storage;
pub mod voice;

use axum::http::{header, HeaderValue, Method};
use axum::routing::get;
use axum::Router;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use config::Config;
use state::AppState;

pub async fn build_state(cfg: Config) -> anyhow::Result<AppState> {
    let db = sqlx::postgres::PgPoolOptions::new().max_connections(20).connect(&cfg.database_url).await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    let store = storage::build(&cfg)?;
    Ok(AppState {
        db,
        hub: Arc::new(gateway::hub::Hub::default()),
        store,
        http: reqwest::Client::new(),
        voice: Arc::new(voice::Voice::default()),
        limiter: Arc::new(ratelimit::RateLimiter::new(cfg.rate_limit_scale)),
        cfg: Arc::new(cfg),
    })
}

pub fn app(st: AppState) -> Router {
    let cors = if st.cfg.cors_origins.is_empty() || st.cfg.cors_origins.iter().any(|o| o == "*") {
        CorsLayer::new().allow_origin(AllowOrigin::any())
    } else {
        let list: Vec<HeaderValue> = st.cfg.cors_origins.iter().filter_map(|o| o.parse().ok()).collect();
        CorsLayer::new().allow_origin(list)
    }
    .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::PUT, Method::DELETE])
    .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);

    let mut router = Router::new()
        .nest("/api", routes::api(st.cfg.max_upload_bytes))
        .route("/gateway", get(gateway::upgrade))
        .route("/files/{*key}", get(routes::files::serve));

    if let Some(dir) = &st.cfg.static_dir {
        // Single-page app: unknown paths fall back to index.html.
        let index = format!("{dir}/index.html");
        router = router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)));
    }

    router.layer(cors).layer(TraceLayer::new_for_http()).with_state(st)
}
