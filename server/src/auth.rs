use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::ApiError;
use crate::id::Id;
use crate::state::AppState;

pub fn hash_password(pw: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("hash: {e}"))
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

pub fn new_token() -> String {
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub async fn create_session(st: &AppState, user_id: Id) -> Result<String, ApiError> {
    let token = new_token();
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, now() + make_interval(days => $3))")
        .bind(token_hash(&token))
        .bind(user_id)
        .bind(st.cfg.session_days as i32)
        .execute(&st.db)
        .await?;
    Ok(token)
}

pub async fn user_for_token(st: &AppState, token: &str) -> Result<Id, ApiError> {
    let row: Option<(Id,)> = sqlx::query_as("SELECT user_id FROM sessions WHERE token_hash = $1 AND expires_at > now()")
        .bind(token_hash(token))
        .fetch_optional(&st.db)
        .await?;
    row.map(|r| r.0).ok_or(ApiError::Unauthorized)
}

/// The logged-in caller. Reads `Authorization: Bearer <token>`.
pub struct Auth {
    pub user_id: Id,
    pub token: String,
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(ApiError::Unauthorized)?;
        let token = header.strip_prefix("Bearer ").unwrap_or(header).trim().to_string();
        let user_id = user_for_token(st, &token).await?;
        // General per-user API budget: bursts of 60, 10/s sustained.
        st.limiter
            .check("api", &user_id.to_string(), 60.0, 10.0)
            .map_err(ApiError::RateLimited)?;
        Ok(Auth { user_id, token })
    }
}
