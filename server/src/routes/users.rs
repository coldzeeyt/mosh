use axum::extract::{Multipart, Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::access;
use crate::auth::Auth;
use crate::error::{bad, ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::Id;
use crate::models::{self, SelfUser, User};
use crate::routes::files;
use crate::state::AppState;

pub async fn me(State(st): State<AppState>, a: Auth) -> ApiResult<Json<SelfUser>> {
    Ok(Json(SelfUser::from(&models::user_row(&st.db, a.user_id).await?)))
}

#[derive(Deserialize)]
pub struct PatchMe {
    display_name: Option<String>,
    status: Option<String>,
    remove_avatar: Option<bool>,
}

pub async fn patch_me(State(st): State<AppState>, a: Auth, Json(b): Json<PatchMe>) -> ApiResult<Json<SelfUser>> {
    if let Some(d) = &b.display_name {
        let d = d.trim();
        if d.is_empty() || d.chars().count() > 32 {
            return Err(bad("Display names are 1–32 characters"));
        }
        sqlx::query("UPDATE users SET display_name = $1 WHERE id = $2").bind(d).bind(a.user_id).execute(&st.db).await?;
    }
    if let Some(s) = &b.status {
        if !matches!(s.as_str(), "online" | "idle" | "dnd" | "invisible") {
            return Err(bad("Unknown status"));
        }
        sqlx::query("UPDATE users SET status = $1 WHERE id = $2").bind(s).bind(a.user_id).execute(&st.db).await?;
        st.hub.set_chosen(a.user_id, s);
        crate::gateway::broadcast_presence(&st, a.user_id).await;
    }
    if b.remove_avatar == Some(true) {
        sqlx::query("UPDATE users SET avatar_key = NULL WHERE id = $1").bind(a.user_id).execute(&st.db).await?;
    }
    after_profile_change(&st, a.user_id).await
}

pub async fn upload_avatar(State(st): State<AppState>, a: Auth, mp: Multipart) -> ApiResult<Json<SelfUser>> {
    st.limiter.check("avatar", &a.user_id.to_string(), 5.0, 0.05).map_err(ApiError::RateLimited)?;
    let up = files::read_file(mp, 8 * 1024 * 1024).await?;
    let key = files::store_image(&st, "avatars", up).await?;
    sqlx::query("UPDATE users SET avatar_key = $1 WHERE id = $2").bind(&key).bind(a.user_id).execute(&st.db).await?;
    after_profile_change(&st, a.user_id).await
}

async fn after_profile_change(st: &AppState, uid: Id) -> ApiResult<Json<SelfUser>> {
    let row = models::user_row(&st.db, uid).await?;
    let users = access::related_users(&st.db, uid).await?;
    st.hub.dispatch(&Target::Users(users), "user_update", &User::from(&row));
    Ok(Json(SelfUser::from(&row)))
}

pub async fn get_user(State(st): State<AppState>, _a: Auth, Path(id): Path<Id>) -> ApiResult<Json<User>> {
    Ok(Json(User::from(&models::user_row(&st.db, id).await?)))
}

#[derive(Deserialize)]
pub struct Lookup {
    username: String,
}

pub async fn lookup(State(st): State<AppState>, _a: Auth, Query(q): Query<Lookup>) -> ApiResult<Json<User>> {
    let row: models::UserRow = sqlx::query_as("SELECT id, username, display_name, avatar_key, status FROM users WHERE lower(username) = lower($1)")
        .bind(q.username.trim().trim_start_matches('@'))
        .fetch_optional(&st.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(User::from(&row)))
}

pub async fn read_states(State(st): State<AppState>, a: Auth) -> ApiResult<Json<Value>> {
    let rs: Vec<models::ReadState> = sqlx::query_as("SELECT channel_id, last_read_id, mention_count FROM read_states WHERE user_id = $1")
        .bind(a.user_id)
        .fetch_all(&st.db)
        .await?;
    Ok(Json(json!(rs)))
}
