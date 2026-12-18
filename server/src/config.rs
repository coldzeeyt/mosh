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
    pub voice: VoiceConfig,
}

/// Where clients send media. Voice is off when `sfu_url` or `sfu_secret` is missing.
#[derive(Clone, Debug, Default)]
pub struct VoiceConfig {
    /// Public WebSocket URL of the SFU, e.g. wss://sfu.example.com/ws
    pub sfu_url: Option<String>,
    /// Base URL the API uses for SFU admin calls (defaults from sfu_url).
    pub sfu_admin_url: Option<String>,
    pub sfu_secret: Option<String>,
    /// stun:/turn:/turns: URLs handed to clients.
    pub stun_urls: Vec<String>,
    pub turn_urls: Vec<String>,
    /// coturn static-auth-secret, for time-limited TURN credentials.
    pub turn_secret: Option<String>,
}

impl VoiceConfig {
    pub fn from_env() -> Self {
        let list = |k: &str| var(k).map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        let sfu_url = var("SFU_URL");
        let sfu_admin_url = var("SFU_ADMIN_URL").or_else(|| {
            sfu_url.as_ref().map(|u| {
                let u = u.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1);
                u.trim_end_matches('/').trim_end_matches("/ws").to_string()
            })
        });
        VoiceConfig {
            sfu_url,
            sfu_admin_url,
            sfu_secret: var("SFU_SECRET"),
            stun_urls: list("STUN_URLS"),
            turn_urls: list("TURN_URLS"),
            turn_secret: var("TURN_SECRET"),
        }
    }
    pub fn enabled(&self) -> bool {
        self.sfu_url.is_some() && self.sfu_secret.is_some()
    }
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
            voice: VoiceConfig::from_env(),
        })
    }
}
