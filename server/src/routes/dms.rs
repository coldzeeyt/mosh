use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Auth;
use crate::error::{bad, ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::{self, Id};
use crate::models::{self, Channel, KIND_DM, KIND_GROUP_DM};
use crate::state::AppState;

const MAX_GROUP: usize = 10;

#[derive(Deserialize)]
pub struct OpenDm {
    recipient_ids: Vec<Id>,
    name: Option<String>,
}

pub async fn open(State(st): State<AppState>, a: Auth, Json(b): Json<OpenDm>) -> ApiResult<Json<Channel>> {
    let mut others: Vec<Id> = b.recipient_ids.into_iter().filter(|u| *u != a.user_id).collect();
    others.sort();
    others.dedup();
    if others.is_empty() {
        return Err(bad("Pick at least one person"));
    }
    if others.len() + 1 > MAX_GROUP {
        return Err(bad("Group DMs hold up to 10 people"));
    }
    let found = models::users_by_ids(&st.db, &others).await?;
    if found.len() != others.len() {
        return Err(ApiError::NotFound);
    }

    if others.len() == 1 {
        let existing: Option<(Id,)> = sqlx::query_as(
            "SELECT c.id FROM channels c
             JOIN channel_recipients a ON a.channel_id = c.id AND a.user_id = $1
             JOIN channel_recipients b ON b.channel_id = c.id AND b.user_id = $2
             WHERE c.kind = $3 LIMIT 1",
        )
        .bind(a.user_id)
        .bind(others[0])
        .bind(KIND_DM)
        .fetch_optional(&st.db)
        .await?;
        if let Some((cid,)) = existing {
            return Ok(Json(models::dms_for(&st.db, a.user_id, Some(cid)).await?.pop().ok_or(ApiError::NotFound)?));
        }
    }
    st.limiter.check("open_dm", &a.user_id.to_string(), 10.0, 0.2).map_err(ApiError::RateLimited)?;

    let kind = if others.len() == 1 { KIND_DM } else { KIND_GROUP_DM };
    let cid = id::next();
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO channels (id, kind, name, owner_id) VALUES ($1,$2,$3,$4)")
        .bind(cid)
        .bind(kind)
        .bind(b.name.unwrap_or_default().trim().chars().take(100).collect::<String>())
        .bind(if kind == KIND_GROUP_DM { Some(a.user_id) } else { None })
        .execute(&mut *tx)
        .await?;
    let mut all = others.clone();
    all.push(a.user_id);
    for u in &all {
        sqlx::query("INSERT INTO channel_recipients (channel_id, user_id) VALUES ($1,$2)").bind(cid).bind(u).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    let ch = models::dms_for(&st.db, a.user_id, Some(cid)).await?.pop().ok_or(ApiError::NotFound)?;
    st.hub.dispatch(&Target::Users(all.clone()), "channel_create", &ch);
    for u in &all {
        crate::gateway::send_presences(&st, *u, &all);
    }
    Ok(Json(ch))
}

pub async fn add_recipient(State(st): State<AppState>, a: Auth, Path((cid, uid)): Path<(Id, Id)>) -> ApiResult<Json<Channel>> {
    let c = models::channel(&st.db, cid).await?;
    let rec = models::recipient_ids(&st.db, cid).await?;
    if c.kind != KIND_GROUP_DM || !rec.contains(&a.user_id) {
        return Err(ApiError::NotFound);
    }
    if rec.contains(&uid) {
        return Err(bad("They are already here"));
    }
    if rec.len() >= MAX_GROUP {
        return Err(bad("Group DMs hold up to 10 people"));
    }
    models::user_row(&st.db, uid).await?;
    sqlx::query("INSERT INTO channel_recipients (channel_id, user_id) VALUES ($1,$2)").bind(cid).bind(uid).execute(&st.db).await?;
    let ch = models::dms_for(&st.db, a.user_id, Some(cid)).await?.pop().ok_or(ApiError::NotFound)?;
    let mut all = rec;
    all.push(uid);
    st.hub.dispatch(&Target::Users(vec![uid]), "channel_create", &ch);
    crate::gateway::send_presences(&st, uid, &all);
    for u in &all {
        crate::gateway::send_presences(&st, *u, &[uid]);
    }
    st.hub.dispatch(&Target::Users(all), "channel_update", &ch);
    Ok(Json(ch))
}

pub async fn leave(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>) -> ApiResult<Json<Value>> {
    let c = models::channel(&st.db, cid).await?;
    let rec = models::recipient_ids(&st.db, cid).await?;
    if c.kind != KIND_GROUP_DM || !rec.contains(&a.user_id) {
        return Err(bad("Only group DMs can be left"));
    }
    crate::voice::leave_where(&st, |v| v.user_id == a.user_id && v.channel_id == cid).await;
    sqlx::query("DELETE FROM channel_recipients WHERE channel_id = $1 AND user_id = $2").bind(cid).bind(a.user_id).execute(&st.db).await?;
    st.hub.dispatch(&Target::Users(vec![a.user_id]), "channel_delete", &json!({ "id": cid, "server_id": null }));
    let rest: Vec<Id> = rec.into_iter().filter(|u| *u != a.user_id).collect();
    if rest.is_empty() {
        sqlx::query("DELETE FROM channels WHERE id = $1").bind(cid).execute(&st.db).await?;
    } else {
        if c.owner_id == Some(a.user_id) {
            sqlx::query("UPDATE channels SET owner_id = $1 WHERE id = $2").bind(rest[0]).bind(cid).execute(&st.db).await?;
        }
        let ch = models::dms_for(&st.db, rest[0], Some(cid)).await?.pop().ok_or(ApiError::NotFound)?;
        st.hub.dispatch(&Target::Users(rest), "channel_update", &ch);
    }
    Ok(Json(json!({})))
}
