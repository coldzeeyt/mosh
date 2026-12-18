use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: String,
    pub database_url: String,
    /// "local" or "s3"
    pub storage: String,
    pub storage_dir: String,
    pub max_upload_bytes: usize,
    pub static_dir: Option<String>,
    pub cors_origins: Vec<String>,
    /// Allow link previews of private/loopback addresses (tests only).
    pub allow_private_previews: bool,
    pub session_days: i64,
    pub rate_limit_scale: f64,
}

fn var(k: &str) -> Option<String> {
    env::var(k).ok().filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let port = var("PORT").unwrap_or_else(|| "8080".into());
        Ok(Config {
            bind: var("BIND").unwrap_or_else(|| format!("0.0.0.0:{port}")),
            database_url: var("DATABASE_URL")
                .ok_or_else(|| anyhow::anyhow!("DATABASE_URL is required"))?,
            storage: var("STORAGE").unwrap_or_else(|| {
                if var("S3_BUCKET").is_some() || var("BUCKET").is_some() { "s3".into() } else { "local".into() }
            }),
            storage_dir: var("STORAGE_DIR").unwrap_or_else(|| "./data/files".into()),
            max_upload_bytes: var("MAX_UPLOAD_MB").and_then(|v| v.parse().ok()).unwrap_or(25usize) * 1024 * 1024,
            static_dir: var("STATIC_DIR"),
            cors_origins: var("CORS_ORIGINS")
                .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default(),
            allow_private_previews: var("ALLOW_PRIVATE_PREVIEWS").as_deref() == Some("1"),
            session_days: var("SESSION_DAYS").and_then(|v| v.parse().ok()).unwrap_or(30),
            rate_limit_scale: var("RATE_LIMIT_SCALE").and_then(|v| v.parse().ok()).unwrap_or(1.0),
        })
    }
}
