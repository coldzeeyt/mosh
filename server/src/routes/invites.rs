use axum::extract::{Path, State};
use axum::Json;
use chrono::{Duration, Utc};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::access::{member_perms, require};
use crate::auth::Auth;
use crate::error::{bad, ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::Id;
use crate::models::{self, Invite};
use crate::perms;
use crate::state::AppState;

const INVITE_COLS: &str = "code, server_id, inviter_id, max_uses, uses, expires_at, created_at";

fn new_code() -> String {
    const ABC: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut r = rand::thread_rng();
    (0..8).map(|_| ABC[r.gen_range(0..ABC.len())] as char).collect()
}

#[derive(Deserialize, Default)]
pub struct CreateInvite {
    #[serde(default)]
    max_uses: i32,
    /// Seconds; 0 or missing = never expires.
    #[serde(default)]
    max_age: i64,
}

pub async fn create(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>, body: Option<Json<CreateInvite>>) -> ApiResult<Json<Invite>> {
    require(&st.db, sid, a.user_id, perms::CREATE_INVITE).await?;
    st.limiter.check("invite", &a.user_id.to_string(), 10.0, 0.1).map_err(ApiError::RateLimited)?;
    let b = body.map(|b| b.0).unwrap_or_default();
    if b.max_uses < 0 || b.max_uses > 1000 || b.max_age < 0 || b.max_age > 60 * 60 * 24 * 30 {
        return Err(bad("Invalid invite settings"));
    }
    let expires = if b.max_age > 0 { Some(Utc::now() + Duration::seconds(b.max_age)) } else { None };
    let inv: Invite = sqlx::query_as(&format!(
        "INSERT INTO invites (code, server_id, inviter_id, max_uses, expires_at) VALUES ($1,$2,$3,$4,$5) RETURNING {INVITE_COLS}"
    ))
    .bind(new_code())
    .bind(sid)
    .bind(a.user_id)
    .bind(b.max_uses)
    .bind(expires)
    .fetch_one(&st.db)
    .await?;
    Ok(Json(inv))
}

pub async fn list(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Vec<Invite>>> {
    require(&st.db, sid, a.user_id, perms::MANAGE_SERVER).await?;
    Ok(Json(
        sqlx::query_as(&format!("SELECT {INVITE_COLS} FROM invites WHERE server_id = $1 ORDER BY created_at DESC"))
            .bind(sid)
            .fetch_all(&st.db)
            .await?,
    ))
}

async fn valid_invite(st: &AppState, code: &str) -> ApiResult<Invite> {
    let inv: Invite = sqlx::query_as(&format!("SELECT {INVITE_COLS} FROM invites WHERE code = $1"))
        .bind(code)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| bad("This invite is invalid or has expired"))?;
    if inv.expires_at.map(|e| e < Utc::now()).unwrap_or(false) || (inv.max_uses > 0 && inv.uses >= inv.max_uses) {
        return Err(bad("This invite is invalid or has expired"));
    }
    Ok(inv)
}

pub async fn preview(State(st): State<AppState>, _a: Auth, Path(code): Path<String>) -> ApiResult<Json<Value>> {
    let inv = valid_invite(&st, &code).await?;
    let s = models::server(&st.db, inv.server_id).await?;
    let count: (i64,) = sqlx::query_as("SELECT count(*) FROM server_members WHERE server_id = $1").bind(s.id).fetch_one(&st.db).await?;
    let inviter = models::user_row(&st.db, inv.inviter_id).await.ok().map(|u| models::User::from(&u));
    Ok(Json(json!({ "code": inv.code, "server": s, "member_count": count.0, "inviter": inviter })))
}

pub async fn accept(State(st): State<AppState>, a: Auth, Path(code): Path<String>) -> ApiResult<Json<Value>> {
    st.limiter.check("join", &a.user_id.to_string(), 10.0, 0.1).map_err(ApiError::RateLimited)?;
    let inv = valid_invite(&st, &code).await?;
    let sid = inv.server_id;
    if member_perms(&st.db, sid, a.user_id).await.is_ok() {
        let full = models::full_servers(&st.db, &[sid]).await?;
        return Ok(Json(json!(full[0])));
    }
    let banned: Option<(Id,)> = sqlx::query_as("SELECT user_id FROM bans WHERE server_id = $1 AND user_id = $2").bind(sid).bind(a.user_id).fetch_optional(&st.db).await?;
    if banned.is_some() {
        return Err(ApiError::Forbidden("You are banned from this server"));
    }
    let mut tx = st.db.begin().await?;
    let used = sqlx::query("UPDATE invites SET uses = uses + 1 WHERE code = $1 AND (max_uses = 0 OR uses < max_uses)").bind(&code).execute(&mut *tx).await?;
    if used.rows_affected() == 0 {
        return Err(bad("This invite is invalid or has expired"));
    }
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1,$2) ON CONFLICT DO NOTHING").bind(sid).bind(a.user_id).execute(&mut *tx).await?;
    tx.commit().await?;

    let m = models::member(&st.db, sid, a.user_id).await?;
    st.hub.dispatch(&Target::Server(sid), "member_add", &m);
    st.hub.subscribe(a.user_id, sid);
    let full = models::full_servers(&st.db, &[sid]).await?;
    let v = json!(full[0]);
    st.hub.dispatch(&Target::Users(vec![a.user_id]), "server_create", &v);
    let member_ids: Vec<Id> = full[0].members.iter().map(|m| m.user.id).collect();
    crate::gateway::send_presences(&st, a.user_id, &member_ids);
    crate::gateway::broadcast_presence(&st, a.user_id).await;
    Ok(Json(v))
}

pub async fn delete(State(st): State<AppState>, a: Auth, Path(code): Path<String>) -> ApiResult<Json<Value>> {
    let inv: Invite = sqlx::query_as(&format!("SELECT {INVITE_COLS} FROM invites WHERE code = $1")).bind(&code).fetch_one(&st.db).await?;
    if inv.inviter_id != a.user_id {
        require(&st.db, inv.server_id, a.user_id, perms::MANAGE_SERVER).await?;
    }
    sqlx::query("DELETE FROM invites WHERE code = $1").bind(&code).execute(&st.db).await?;
    Ok(Json(json!({})))
}
