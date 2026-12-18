use axum::extract::{Multipart, Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::access::{self, member_perms, require};
use crate::auth::Auth;
use crate::error::{bad, ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::{self, Id};
use crate::models::{self, Channel, Role, KIND_CATEGORY, KIND_TEXT, KIND_VOICE};
use crate::perms;
use crate::routes::files;
use crate::state::AppState;

fn check_name(n: &str, what: &str) -> ApiResult<String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 100 {
        return Err(bad(format!("{what} names are 1–100 characters")));
    }
    Ok(n.to_string())
}

#[derive(Deserialize)]
pub struct CreateServer {
    name: String,
}

pub async fn create(State(st): State<AppState>, a: Auth, Json(b): Json<CreateServer>) -> ApiResult<Json<Value>> {
    st.limiter.check("create_server", &a.user_id.to_string(), 5.0, 1.0 / 60.0).map_err(ApiError::RateLimited)?;
    let name = check_name(&b.name, "Server")?;
    let sid = id::next();
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO servers (id, name, owner_id) VALUES ($1,$2,$3)").bind(sid).bind(&name).bind(a.user_id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO roles (id, server_id, name, permissions, position) VALUES ($1,$1,'@everyone',$2,0)")
        .bind(sid)
        .bind(perms::DEFAULT_EVERYONE)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1,$2)").bind(sid).bind(a.user_id).execute(&mut *tx).await?;
    let text_cat = id::next();
    let voice_cat = id::next();
    let ins = "INSERT INTO channels (id, server_id, kind, name, parent_id, position) VALUES ($1,$2,$3,$4,$5,$6)";
    sqlx::query(ins).bind(text_cat).bind(sid).bind(KIND_CATEGORY).bind("Text channels").bind(None::<Id>).bind(0).execute(&mut *tx).await?;
    sqlx::query(ins).bind(voice_cat).bind(sid).bind(KIND_CATEGORY).bind("Voice channels").bind(None::<Id>).bind(1).execute(&mut *tx).await?;
    sqlx::query(ins).bind(id::next()).bind(sid).bind(KIND_TEXT).bind("general").bind(Some(text_cat)).bind(0).execute(&mut *tx).await?;
    sqlx::query(ins).bind(id::next()).bind(sid).bind(KIND_VOICE).bind("General").bind(Some(voice_cat)).bind(0).execute(&mut *tx).await?;
    tx.commit().await?;

    st.hub.subscribe(a.user_id, sid);
    let full = models::full_servers(&st.db, &[sid]).await?;
    let v = json!(full[0]);
    st.hub.dispatch(&Target::Users(vec![a.user_id]), "server_create", &v);
    Ok(Json(v))
}

pub async fn get(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Value>> {
    member_perms(&st.db, sid, a.user_id).await?;
    let full = models::full_servers(&st.db, &[sid]).await?;
    Ok(Json(json!(full[0])))
}

#[derive(Deserialize)]
pub struct PatchServer {
    name: Option<String>,
    remove_icon: Option<bool>,
}

pub async fn patch(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>, Json(b): Json<PatchServer>) -> ApiResult<Json<models::Server>> {
    require(&st.db, sid, a.user_id, perms::MANAGE_SERVER).await?;
    if let Some(n) = b.name {
        let n = check_name(&n, "Server")?;
        sqlx::query("UPDATE servers SET name = $1 WHERE id = $2").bind(n).bind(sid).execute(&st.db).await?;
    }
    if b.remove_icon == Some(true) {
        sqlx::query("UPDATE servers SET icon_key = NULL WHERE id = $1").bind(sid).execute(&st.db).await?;
    }
    let s = models::server(&st.db, sid).await?;
    st.hub.dispatch(&Target::Server(sid), "server_update", &s);
    Ok(Json(s))
}

pub async fn upload_icon(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>, mp: Multipart) -> ApiResult<Json<models::Server>> {
    require(&st.db, sid, a.user_id, perms::MANAGE_SERVER).await?;
    let up = files::read_file(mp, 8 * 1024 * 1024).await?;
    let key = files::store_image(&st, "icons", up).await?;
    sqlx::query("UPDATE servers SET icon_key = $1 WHERE id = $2").bind(key).bind(sid).execute(&st.db).await?;
    let s = models::server(&st.db, sid).await?;
    st.hub.dispatch(&Target::Server(sid), "server_update", &s);
    Ok(Json(s))
}

pub async fn delete(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Value>> {
    let mp = member_perms(&st.db, sid, a.user_id).await?;
    if !mp.is_owner {
        return Err(ApiError::Forbidden("Only the owner can delete a server"));
    }
    // Tell everyone before the membership rows go away.
    let d = json!({ "id": sid });
    st.hub.dispatch(&Target::Server(sid), "server_delete", &d);
    crate::voice::leave_where(&st, |v| v.server_id == Some(sid)).await;
    let members: Vec<(Id,)> = sqlx::query_as("SELECT user_id FROM server_members WHERE server_id = $1").bind(sid).fetch_all(&st.db).await?;
    sqlx::query("DELETE FROM servers WHERE id = $1").bind(sid).execute(&st.db).await?;
    for (u,) in members {
        st.hub.unsubscribe(u, sid);
    }
    Ok(Json(json!({})))
}

/// Remove a member and notify everyone, including the removed user.
pub async fn remove_member(st: &AppState, sid: Id, uid: Id) -> ApiResult<()> {
    let r = sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2").bind(sid).bind(uid).execute(&st.db).await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    sqlx::query("DELETE FROM read_states WHERE user_id = $1 AND channel_id IN (SELECT id FROM channels WHERE server_id = $2)")
        .bind(uid)
        .bind(sid)
        .execute(&st.db)
        .await?;
    crate::voice::leave_where(st, |v| v.user_id == uid && v.server_id == Some(sid)).await;
    let d = json!({ "server_id": sid, "user_id": uid });
    st.hub.dispatch(&Target::Server(sid), "member_remove", &d);
    st.hub.unsubscribe(uid, sid);
    st.hub.dispatch(&Target::Users(vec![uid]), "server_delete", &json!({ "id": sid }));
    Ok(())
}

pub async fn leave(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Value>> {
    let mp = member_perms(&st.db, sid, a.user_id).await?;
    if mp.is_owner {
        return Err(bad("The owner can't leave. Delete the server or hand it over first."));
    }
    remove_member(&st, sid, a.user_id).await?;
    Ok(Json(json!({})))
}

pub async fn members(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Vec<models::Member>>> {
    member_perms(&st.db, sid, a.user_id).await?;
    Ok(Json(models::members_for(&st.db, &[sid], None).await?))
}

/// The actor must outrank the target, and the target can't be the owner.
async fn outranks(st: &AppState, sid: Id, actor: Id, target: Id, p: i64) -> ApiResult<()> {
    let me = require(&st.db, sid, actor, p).await?;
    let them = member_perms(&st.db, sid, target).await?;
    if them.is_owner || (!me.is_owner && them.top_position >= me.top_position) {
        return Err(ApiError::Forbidden("That member's role is equal to or above yours"));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct PatchMember {
    nickname: Option<Option<String>>,
    roles: Option<Vec<Id>>,
    /// null clears a timeout.
    #[serde(default, deserialize_with = "double_opt")]
    muted_until: Option<Option<DateTime<Utc>>>,
}

fn double_opt<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

pub async fn patch_member(
    State(st): State<AppState>,
    a: Auth,
    Path((sid, uid)): Path<(Id, Id)>,
    Json(b): Json<PatchMember>,
) -> ApiResult<Json<models::Member>> {
    if let Some(nick) = &b.nickname {
        if uid != a.user_id {
            outranks(&st, sid, a.user_id, uid, perms::MANAGE_SERVER).await?;
        } else {
            member_perms(&st.db, sid, uid).await?;
        }
        let nick = nick.as_ref().map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        if nick.as_ref().map(|n| n.chars().count() > 32).unwrap_or(false) {
            return Err(bad("Nicknames can be up to 32 characters"));
        }
        sqlx::query("UPDATE server_members SET nickname = $1 WHERE server_id = $2 AND user_id = $3").bind(nick).bind(sid).bind(uid).execute(&st.db).await?;
    }
    if let Some(roles) = &b.roles {
        let me = require(&st.db, sid, a.user_id, perms::MANAGE_ROLES).await?;
        if uid != a.user_id {
            outranks(&st, sid, a.user_id, uid, perms::MANAGE_ROLES).await?;
        }
        let all = models::roles_for(&st.db, &[sid]).await?;
        let current: Vec<(Id,)> = sqlx::query_as("SELECT role_id FROM member_roles WHERE server_id = $1 AND user_id = $2").bind(sid).bind(uid).fetch_all(&st.db).await?;
        // Only roles below the actor's top role may be added or removed.
        for r in &all {
            let had = current.iter().any(|c| c.0 == r.id);
            let wants = roles.contains(&r.id);
            if had != wants && !me.is_owner && r.position >= me.top_position {
                return Err(ApiError::Forbidden("You can only assign roles below your own"));
            }
        }
        let mut tx = st.db.begin().await?;
        sqlx::query("DELETE FROM member_roles WHERE server_id = $1 AND user_id = $2").bind(sid).bind(uid).execute(&mut *tx).await?;
        for r in all.iter().filter(|r| roles.contains(&r.id) && r.id != sid) {
            sqlx::query("INSERT INTO member_roles (server_id, user_id, role_id) VALUES ($1,$2,$3)").bind(sid).bind(uid).bind(r.id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    if let Some(until) = b.muted_until {
        outranks(&st, sid, a.user_id, uid, perms::MUTE_MEMBERS).await?;
        sqlx::query("UPDATE server_members SET muted_until = $1 WHERE server_id = $2 AND user_id = $3").bind(until).bind(sid).bind(uid).execute(&st.db).await?;
    }
    let m = models::member(&st.db, sid, uid).await?;
    st.hub.dispatch(&Target::Server(sid), "member_update", &m);
    Ok(Json(m))
}

pub async fn kick(State(st): State<AppState>, a: Auth, Path((sid, uid)): Path<(Id, Id)>) -> ApiResult<Json<Value>> {
    outranks(&st, sid, a.user_id, uid, perms::KICK_MEMBERS).await?;
    remove_member(&st, sid, uid).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize, Default)]
pub struct BanBody {
    #[serde(default)]
    reason: String,
}

pub async fn ban(
    State(st): State<AppState>,
    a: Auth,
    Path((sid, uid)): Path<(Id, Id)>,
    body: Option<Json<BanBody>>,
) -> ApiResult<Json<Value>> {
    let is_member = member_perms(&st.db, sid, uid).await.is_ok();
    if is_member {
        outranks(&st, sid, a.user_id, uid, perms::BAN_MEMBERS).await?;
    } else {
        require(&st.db, sid, a.user_id, perms::BAN_MEMBERS).await?;
    }
    let reason: String = body.map(|b| b.0.reason).unwrap_or_default().chars().take(500).collect();
    sqlx::query("INSERT INTO bans (server_id, user_id, reason, banned_by) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING")
        .bind(sid)
        .bind(uid)
        .bind(reason)
        .bind(a.user_id)
        .execute(&st.db)
        .await?;
    if is_member {
        remove_member(&st, sid, uid).await?;
    }
    Ok(Json(json!({})))
}

pub async fn unban(State(st): State<AppState>, a: Auth, Path((sid, uid)): Path<(Id, Id)>) -> ApiResult<Json<Value>> {
    require(&st.db, sid, a.user_id, perms::BAN_MEMBERS).await?;
    sqlx::query("DELETE FROM bans WHERE server_id = $1 AND user_id = $2").bind(sid).bind(uid).execute(&st.db).await?;
    Ok(Json(json!({})))
}

pub async fn bans(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>) -> ApiResult<Json<Value>> {
    require(&st.db, sid, a.user_id, perms::BAN_MEMBERS).await?;
    let rows: Vec<(Id, String, DateTime<Utc>)> = sqlx::query_as("SELECT user_id, reason, created_at FROM bans WHERE server_id = $1 ORDER BY created_at DESC")
        .bind(sid)
        .fetch_all(&st.db)
        .await?;
    let ids: Vec<Id> = rows.iter().map(|r| r.0).collect();
    let users = models::users_by_ids(&st.db, &ids).await?;
    Ok(Json(json!(rows
        .iter()
        .map(|r| json!({ "user": users.get(&r.0), "reason": r.1, "created_at": r.2 }))
        .collect::<Vec<_>>())))
}

// ---- roles ----

#[derive(Deserialize)]
pub struct RoleBody {
    name: Option<String>,
    color: Option<i32>,
    permissions: Option<i64>,
    position: Option<i32>,
    hoist: Option<bool>,
}

pub async fn create_role(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>, Json(b): Json<RoleBody>) -> ApiResult<Json<Role>> {
    let me = require(&st.db, sid, a.user_id, perms::MANAGE_ROLES).await?;
    let p = b.permissions.unwrap_or(0) & perms::ALL;
    if !me.is_owner && p & !me.bits != 0 {
        return Err(ApiError::Forbidden("You can't grant permissions you don't have"));
    }
    let name = check_name(b.name.as_deref().unwrap_or("new role"), "Role")?;
    let max: (Option<i32>,) = sqlx::query_as("SELECT max(position) FROM roles WHERE server_id = $1").bind(sid).fetch_one(&st.db).await?;
    let mut pos = b.position.unwrap_or(1).max(1);
    if !me.is_owner {
        pos = pos.min(me.top_position - 1).max(1);
    }
    pos = pos.min(max.0.unwrap_or(0) + 1);
    let rid = id::next();
    sqlx::query("UPDATE roles SET position = position + 1 WHERE server_id = $1 AND position >= $2 AND id <> $1").bind(sid).bind(pos).execute(&st.db).await?;
    let role: Role = sqlx::query_as(
        "INSERT INTO roles (id, server_id, name, color, permissions, position, hoist) VALUES ($1,$2,$3,$4,$5,$6,$7)
         RETURNING id, server_id, name, color, permissions, position, hoist",
    )
    .bind(rid)
    .bind(sid)
    .bind(name)
    .bind(b.color.unwrap_or(0))
    .bind(p)
    .bind(pos)
    .bind(b.hoist.unwrap_or(false))
    .fetch_one(&st.db)
    .await?;
    broadcast_roles(&st, sid).await?;
    Ok(Json(role))
}

async fn broadcast_roles(st: &AppState, sid: Id) -> ApiResult<()> {
    for r in models::roles_for(&st.db, &[sid]).await? {
        st.hub.dispatch(&Target::Server(sid), "role_update", &r);
    }
    Ok(())
}

async fn role_in(st: &AppState, sid: Id, rid: Id) -> ApiResult<Role> {
    Ok(sqlx::query_as("SELECT id, server_id, name, color, permissions, position, hoist FROM roles WHERE id = $1 AND server_id = $2")
        .bind(rid)
        .bind(sid)
        .fetch_one(&st.db)
        .await?)
}

pub async fn patch_role(State(st): State<AppState>, a: Auth, Path((sid, rid)): Path<(Id, Id)>, Json(b): Json<RoleBody>) -> ApiResult<Json<Role>> {
    let me = require(&st.db, sid, a.user_id, perms::MANAGE_ROLES).await?;
    let role = role_in(&st, sid, rid).await?;
    if !me.is_owner && rid != sid && role.position >= me.top_position {
        return Err(ApiError::Forbidden("You can only edit roles below your own"));
    }
    if let Some(p) = b.permissions {
        let p = p & perms::ALL;
        if !me.is_owner && (p ^ role.permissions) & !me.bits != 0 {
            return Err(ApiError::Forbidden("You can't change permissions you don't have"));
        }
        sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2").bind(p).bind(rid).execute(&st.db).await?;
    }
    if let Some(n) = b.name {
        if rid != sid {
            sqlx::query("UPDATE roles SET name = $1 WHERE id = $2").bind(check_name(&n, "Role")?).bind(rid).execute(&st.db).await?;
        }
    }
    if let Some(c) = b.color {
        sqlx::query("UPDATE roles SET color = $1 WHERE id = $2").bind(c & 0xffffff).bind(rid).execute(&st.db).await?;
    }
    if let Some(h) = b.hoist {
        sqlx::query("UPDATE roles SET hoist = $1 WHERE id = $2").bind(h).bind(rid).execute(&st.db).await?;
    }
    if let Some(mut pos) = b.position.filter(|_| rid != sid) {
        pos = pos.max(1);
        if !me.is_owner {
            pos = pos.min(me.top_position - 1);
        }
        // Move: shift the roles in between, keeping positions dense.
        let old = role.position;
        let mut tx = st.db.begin().await?;
        if pos > old {
            sqlx::query("UPDATE roles SET position = position - 1 WHERE server_id = $1 AND id <> $1 AND position > $2 AND position <= $3").bind(sid).bind(old).bind(pos).execute(&mut *tx).await?;
        } else if pos < old {
            sqlx::query("UPDATE roles SET position = position + 1 WHERE server_id = $1 AND id <> $1 AND position >= $2 AND position < $3").bind(sid).bind(pos).bind(old).execute(&mut *tx).await?;
        }
        sqlx::query("UPDATE roles SET position = $1 WHERE id = $2").bind(pos).bind(rid).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    broadcast_roles(&st, sid).await?;
    Ok(Json(role_in(&st, sid, rid).await?))
}

pub async fn delete_role(State(st): State<AppState>, a: Auth, Path((sid, rid)): Path<(Id, Id)>) -> ApiResult<Json<Value>> {
    let me = require(&st.db, sid, a.user_id, perms::MANAGE_ROLES).await?;
    if rid == sid {
        return Err(bad("The @everyone role can't be deleted"));
    }
    let role = role_in(&st, sid, rid).await?;
    if !me.is_owner && role.position >= me.top_position {
        return Err(ApiError::Forbidden("You can only delete roles below your own"));
    }
    sqlx::query("DELETE FROM roles WHERE id = $1").bind(rid).execute(&st.db).await?;
    sqlx::query("UPDATE roles SET position = position - 1 WHERE server_id = $1 AND id <> $1 AND position > $2").bind(sid).bind(role.position).execute(&st.db).await?;
    st.hub.dispatch(&Target::Server(sid), "role_delete", &json!({ "id": rid, "server_id": sid }));
    broadcast_roles(&st, sid).await?;
    Ok(Json(json!({})))
}

// ---- channels ----

#[derive(Deserialize)]
pub struct ChannelBody {
    name: Option<String>,
    kind: Option<i16>,
    topic: Option<String>,
    #[serde(default, deserialize_with = "double_opt")]
    parent_id: Option<Option<Id>>,
    position: Option<i32>,
    bitrate: Option<i32>,
    user_limit: Option<i32>,
}

fn check_bitrate(b: i32) -> ApiResult<i32> {
    if !(8_000..=128_000).contains(&b) {
        return Err(bad("Bitrate must be between 8 and 128 kbps"));
    }
    Ok(b)
}

fn check_limit(l: i32) -> ApiResult<i32> {
    if !(0..=99).contains(&l) {
        return Err(bad("User limit must be between 0 and 99"));
    }
    Ok(l)
}

fn channel_name(kind: i16, n: &str) -> ApiResult<String> {
    let n = check_name(n, "Channel")?;
    Ok(if kind == KIND_TEXT {
        // Text channels read like slugs.
        let s: String = n.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
        s.chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).collect()
    } else {
        n
    })
}

async fn check_parent(st: &AppState, sid: Id, parent: Option<Id>) -> ApiResult<()> {
    if let Some(p) = parent {
        let c = models::channel(&st.db, p).await.map_err(|_| bad("Unknown category"))?;
        if c.server_id != Some(sid) || c.kind != KIND_CATEGORY {
            return Err(bad("Unknown category"));
        }
    }
    Ok(())
}

pub async fn create_channel(State(st): State<AppState>, a: Auth, Path(sid): Path<Id>, Json(b): Json<ChannelBody>) -> ApiResult<Json<Channel>> {
    require(&st.db, sid, a.user_id, perms::MANAGE_CHANNELS).await?;
    let kind = b.kind.unwrap_or(KIND_TEXT);
    if !matches!(kind, KIND_TEXT | KIND_VOICE | KIND_CATEGORY) {
        return Err(bad("Unknown channel type"));
    }
    let name = channel_name(kind, b.name.as_deref().unwrap_or(""))?;
    if name.is_empty() {
        return Err(bad("Channel names need at least one letter or number"));
    }
    let parent = if kind == KIND_CATEGORY { None } else { b.parent_id.flatten() };
    check_parent(&st, sid, parent).await?;
    let pos: (Option<i32>,) = sqlx::query_as("SELECT max(position) FROM channels WHERE server_id = $1 AND parent_id IS NOT DISTINCT FROM $2")
        .bind(sid)
        .bind(parent)
        .fetch_one(&st.db)
        .await?;
    let c: Channel = sqlx::query_as(&format!(
        "INSERT INTO channels (id, server_id, kind, name, topic, parent_id, position, bitrate, user_limit) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING {}",
        models::CHANNEL_COLS
    ))
    .bind(id::next())
    .bind(sid)
    .bind(kind)
    .bind(name)
    .bind(b.topic.unwrap_or_default().chars().take(1024).collect::<String>())
    .bind(parent)
    .bind(b.position.unwrap_or(pos.0.map(|p| p + 1).unwrap_or(0)))
    .bind(check_bitrate(b.bitrate.unwrap_or(64_000))?)
    .bind(check_limit(b.user_limit.unwrap_or(0))?)
    .fetch_one(&st.db)
    .await?;
    st.hub.dispatch(&Target::Server(sid), "channel_create", &c);
    Ok(Json(c))
}

pub async fn patch_channel(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>, Json(b): Json<ChannelBody>) -> ApiResult<Json<Channel>> {
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    let c = acc.channel;
    match c.server_id {
        Some(sid) => {
            require(&st.db, sid, a.user_id, perms::MANAGE_CHANNELS).await?;
            if let Some(n) = &b.name {
                let n = channel_name(c.kind, n)?;
                if n.is_empty() {
                    return Err(bad("Channel names need at least one letter or number"));
                }
                sqlx::query("UPDATE channels SET name = $1 WHERE id = $2").bind(n).bind(cid).execute(&st.db).await?;
            }
            if let Some(t) = &b.topic {
                sqlx::query("UPDATE channels SET topic = $1 WHERE id = $2").bind(t.chars().take(1024).collect::<String>()).bind(cid).execute(&st.db).await?;
            }
            if let Some(p) = b.parent_id {
                if c.kind != KIND_CATEGORY {
                    check_parent(&st, sid, p).await?;
                    sqlx::query("UPDATE channels SET parent_id = $1 WHERE id = $2").bind(p).bind(cid).execute(&st.db).await?;
                }
            }
            if let Some(p) = b.position {
                sqlx::query("UPDATE channels SET position = $1 WHERE id = $2").bind(p).bind(cid).execute(&st.db).await?;
            }
            if let Some(v) = b.bitrate {
                sqlx::query("UPDATE channels SET bitrate = $1 WHERE id = $2").bind(check_bitrate(v)?).bind(cid).execute(&st.db).await?;
            }
            if let Some(v) = b.user_limit {
                sqlx::query("UPDATE channels SET user_limit = $1 WHERE id = $2").bind(check_limit(v)?).bind(cid).execute(&st.db).await?;
            }
            let c = models::channel(&st.db, cid).await?;
            st.hub.dispatch(&Target::Server(sid), "channel_update", &c);
            Ok(Json(c))
        }
        None => {
            // Group DMs: any member can rename.
            if c.kind != models::KIND_GROUP_DM {
                return Err(bad("DMs can't be renamed"));
            }
            if let Some(n) = &b.name {
                let n: String = n.trim().chars().take(100).collect();
                sqlx::query("UPDATE channels SET name = $1 WHERE id = $2").bind(n).bind(cid).execute(&st.db).await?;
            }
            let ch = models::dms_for(&st.db, a.user_id, Some(cid)).await?.pop().ok_or(ApiError::NotFound)?;
            st.hub.dispatch(&acc.audience, "channel_update", &ch);
            Ok(Json(ch))
        }
    }
}

pub async fn delete_channel(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>) -> ApiResult<Json<Value>> {
    let c = models::channel(&st.db, cid).await?;
    let sid = c.server_id.ok_or_else(|| bad("Leave a DM instead of deleting it"))?;
    require(&st.db, sid, a.user_id, perms::MANAGE_CHANNELS).await?;
    crate::voice::leave_where(&st, |v| v.channel_id == cid).await;
    sqlx::query("DELETE FROM channels WHERE id = $1").bind(cid).execute(&st.db).await?;
    st.hub.dispatch(&Target::Server(sid), "channel_delete", &json!({ "id": cid, "server_id": sid }));
    if c.kind == KIND_CATEGORY {
        // Children were un-parented by ON DELETE SET NULL.
        for ch in models::channels_for(&st.db, &[sid]).await?.into_iter().filter(|x| x.parent_id.is_none() && x.kind != KIND_CATEGORY) {
            st.hub.dispatch(&Target::Server(sid), "channel_update", &ch);
        }
    }
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct VoiceModBody {
    mute: bool,
}

/// Server-mute a member who is in voice.
pub async fn voice_mute(State(st): State<AppState>, a: Auth, Path((sid, uid)): Path<(Id, Id)>, Json(b): Json<VoiceModBody>) -> ApiResult<Json<Value>> {
    outranks(&st, sid, a.user_id, uid, perms::MUTE_MEMBERS).await?;
    if !crate::voice::set_server_mute(&st, sid, uid, b.mute).await {
        return Err(bad("They aren't in a voice channel"));
    }
    Ok(Json(json!({})))
}

/// Disconnect a member from voice.
pub async fn voice_disconnect(State(st): State<AppState>, a: Auth, Path((sid, uid)): Path<(Id, Id)>) -> ApiResult<Json<Value>> {
    outranks(&st, sid, a.user_id, uid, perms::MUTE_MEMBERS).await?;
    crate::voice::leave_where(&st, |v| v.user_id == uid && v.server_id == Some(sid)).await;
    Ok(Json(json!({})))
}
