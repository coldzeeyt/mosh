use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;

use crate::auth::{self, Auth};
use crate::error::{bad, ApiError, ApiResult};
use crate::id;
use crate::models::{self, SelfUser, UserRow};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct Register {
    username: String,
    display_name: Option<String>,
    password: String,
}

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

pub fn client_ip(headers: &HeaderMap, addr: &SocketAddr) -> String {
    headers
        // The proxy in front of us appends the real client address last.
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| addr.ip().to_string())
}

pub fn valid_username(u: &str) -> bool {
    (2..=32).contains(&u.len()) && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

pub async fn register(
    State(st): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<Register>,
) -> ApiResult<Json<Value>> {
    st.limiter.check("register", &client_ip(&headers, &addr), 5.0, 1.0 / 60.0).map_err(ApiError::RateLimited)?;
    let username = b.username.trim().to_string();
    if !valid_username(&username) {
        return Err(bad("Usernames are 2–32 characters: letters, numbers, _ and ."));
    }
    if b.password.chars().count() < 8 {
        return Err(bad("Passwords need at least 8 characters"));
    }
    if b.password.len() > 256 {
        return Err(bad("That password is too long"));
    }
    let display = b.display_name.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| username.clone());
    if display.chars().count() > 32 {
        return Err(bad("Display names can be up to 32 characters"));
    }
    let pw = b.password.clone();
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&pw)).await.map_err(anyhow::Error::from)??;
    let uid = id::next();
    let res = sqlx::query("INSERT INTO users (id, username, display_name, password_hash) VALUES ($1, $2, $3, $4)")
        .bind(uid)
        .bind(&username)
        .bind(&display)
        .bind(&hash)
        .execute(&st.db)
        .await;
    if let Err(sqlx::Error::Database(e)) = &res {
        if e.is_unique_violation() {
            return Err(ApiError::Conflict("That username is taken".into()));
        }
    }
    res?;
    let token = auth::create_session(&st, uid).await?;
    let user = models::user_row(&st.db, uid).await?;
    Ok(Json(json!({ "token": token, "user": SelfUser::from(&user) })))
}

pub async fn login(
    State(st): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<Login>,
) -> ApiResult<Json<Value>> {
    st.limiter.check("login", &client_ip(&headers, &addr), 10.0, 1.0 / 6.0).map_err(ApiError::RateLimited)?;
    let row: Option<(i64, String)> = sqlx::query_as("SELECT id, password_hash FROM users WHERE lower(username) = lower($1)")
        .bind(b.username.trim())
        .fetch_optional(&st.db)
        .await?;
    let pw = b.password.clone();
    let ok = match &row {
        Some((_, hash)) => {
            let h = hash.clone();
            tokio::task::spawn_blocking(move || auth::verify_password(&pw, &h)).await.unwrap_or(false)
        }
        None => false,
    };
    if !ok {
        return Err(ApiError::BadRequest("Wrong username or password".into()));
    }
    let uid = id::Id(row.unwrap().0);
    let token = auth::create_session(&st, uid).await?;
    let user: UserRow = models::user_row(&st.db, uid).await?;
    Ok(Json(json!({ "token": token, "user": SelfUser::from(&user) })))
}

pub async fn logout(State(st): State<AppState>, a: Auth) -> ApiResult<Json<Value>> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1").bind(auth::token_hash(&a.token)).execute(&st.db).await?;
    Ok(Json(json!({})))
}
