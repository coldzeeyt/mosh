use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

use crate::access::{self, ChannelAccess};
use crate::auth::Auth;
use crate::embeds;
use crate::error::{bad, ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::{self, Id};
use crate::models::{self, Message, MessageRow, MESSAGE_COLS};
use crate::perms;
use crate::state::AppState;

pub const MAX_LEN: usize = 4000;

#[derive(Deserialize)]
pub struct History {
    before: Option<Id>,
    after: Option<Id>,
    around: Option<Id>,
    limit: Option<i64>,
}

/// Oldest-first page of messages. `before`/`after`/`around` are message ids.
pub async fn list(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>, Query(q): Query<History>) -> ApiResult<Json<Vec<Message>>> {
    access::channel(&st.db, cid, a.user_id).await?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let mut rows: Vec<MessageRow> = if let Some(after) = q.after {
        sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE channel_id = $1 AND id > $2 ORDER BY id ASC LIMIT $3"))
            .bind(cid)
            .bind(after)
            .bind(limit)
            .fetch_all(&st.db)
            .await?
    } else if let Some(around) = q.around {
        let half = limit / 2;
        let mut older: Vec<MessageRow> = sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE channel_id = $1 AND id < $2 ORDER BY id DESC LIMIT $3"))
            .bind(cid)
            .bind(around)
            .bind(half)
            .fetch_all(&st.db)
            .await?;
        older.reverse();
        let newer: Vec<MessageRow> = sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE channel_id = $1 AND id >= $2 ORDER BY id ASC LIMIT $3"))
            .bind(cid)
            .bind(around)
            .bind(limit - half)
            .fetch_all(&st.db)
            .await?;
        older.extend(newer);
        older
    } else {
        let mut r: Vec<MessageRow> = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLS} FROM messages WHERE channel_id = $1 AND ($2::bigint IS NULL OR id < $2) ORDER BY id DESC LIMIT $3"
        ))
        .bind(cid)
        .bind(q.before)
        .bind(limit)
        .fetch_all(&st.db)
        .await?;
        r.reverse();
        r
    };
    rows.dedup_by_key(|r| r.id);
    Ok(Json(models::hydrate(&st.db, rows).await?))
}

#[derive(Deserialize)]
pub struct Send {
    #[serde(default)]
    content: String,
    reply_to_id: Option<Id>,
    #[serde(default)]
    attachment_ids: Vec<Id>,
    nonce: Option<String>,
}

/// `<@123>` user mentions in a message, plus whether it pings everyone.
pub fn parse_mentions(content: &str) -> (Vec<Id>, bool) {
    let mut ids = vec![];
    let mut rest = content;
    while let Some(i) = rest.find("<@") {
        rest = &rest[i + 2..];
        if let Some(end) = rest.find('>') {
            if let Ok(id) = rest[..end].parse::<i64>() {
                if !ids.contains(&Id(id)) {
                    ids.push(Id(id));
                }
            }
        }
    }
    let everyone = strip_code(content).split(|c: char| c.is_whitespace() || ",.!?;:()".contains(c)).any(|w| w == "@everyone" || w == "@here");
    (ids, everyone)
}

/// Content without code spans/blocks, so `@everyone` inside code doesn't ping.
fn strip_code(s: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for (i, part) in s.split('`').enumerate() {
        if i > 0 {
            in_code = !in_code;
        }
        if !in_code {
            out.push_str(part);
            out.push(' ');
        }
    }
    out
}

/// Keep only mentioned users who can actually see the channel.
async fn valid_mentions(st: &AppState, acc: &ChannelAccess, ids: Vec<Id>) -> ApiResult<Vec<Id>> {
    if ids.is_empty() {
        return Ok(ids);
    }
    let ok: Vec<(Id,)> = match &acc.audience {
        Target::Server(sid) => sqlx::query_as("SELECT user_id FROM server_members WHERE server_id = $1 AND user_id = ANY($2)").bind(sid).bind(&ids).fetch_all(&st.db).await?,
        Target::Users(u) => u.iter().filter(|x| ids.contains(x)).map(|x| (*x,)).collect(),
    };
    let ok: HashSet<Id> = ok.into_iter().map(|r| r.0).collect();
    Ok(ids.into_iter().filter(|i| ok.contains(i)).take(50).collect())
}

pub async fn send(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>, Json(b): Json<Send>) -> ApiResult<Json<Message>> {
    st.limiter.check("send", &a.user_id.to_string(), 10.0, 2.0).map_err(ApiError::RateLimited)?;
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    if !matches!(acc.channel.kind, models::KIND_TEXT | models::KIND_DM | models::KIND_GROUP_DM) {
        return Err(bad("You can't send messages here"));
    }
    acc.require(perms::SEND_MESSAGES)?;
    if acc.muted() {
        return Err(ApiError::Forbidden("You are timed out in this server"));
    }
    let content = b.content.trim().to_string();
    if content.chars().count() > MAX_LEN {
        return Err(bad(format!("Messages can be up to {MAX_LEN} characters")));
    }
    if content.is_empty() && b.attachment_ids.is_empty() {
        return Err(bad("Messages can't be empty"));
    }
    if b.attachment_ids.len() > 10 {
        return Err(bad("Up to 10 files per message"));
    }
    if !b.attachment_ids.is_empty() {
        acc.require(perms::ATTACH_FILES)?;
    }
    if let Some(r) = b.reply_to_id {
        let ok: Option<(Id,)> = sqlx::query_as("SELECT id FROM messages WHERE id = $1 AND channel_id = $2").bind(r).bind(cid).fetch_optional(&st.db).await?;
        if ok.is_none() {
            return Err(bad("The message you replied to is gone"));
        }
    }
    let (ids, everyone) = parse_mentions(&content);
    let mut mentions = valid_mentions(&st, &acc, ids).await?;
    let mention_everyone = everyone && acc.perms.is_some() && acc.can(perms::MENTION_EVERYONE);
    // Replying pings the replied-to author.
    if let Some(r) = b.reply_to_id {
        let author: (Id,) = sqlx::query_as("SELECT author_id FROM messages WHERE id = $1").bind(r).fetch_one(&st.db).await?;
        if author.0 != a.user_id && !mentions.contains(&author.0) {
            mentions.push(author.0);
        }
    }

    let mid = id::next();
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO messages (id, channel_id, author_id, content, reply_to_id, mentions, mention_everyone) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(mid)
        .bind(cid)
        .bind(a.user_id)
        .bind(&content)
        .bind(b.reply_to_id)
        .bind(&mentions)
        .bind(mention_everyone)
        .execute(&mut *tx)
        .await?;
    if !b.attachment_ids.is_empty() {
        let r = sqlx::query("UPDATE attachments SET message_id = $1 WHERE id = ANY($2) AND uploader_id = $3 AND message_id IS NULL")
            .bind(mid)
            .bind(&b.attachment_ids)
            .bind(a.user_id)
            .execute(&mut *tx)
            .await?;
        if r.rows_affected() as usize != b.attachment_ids.len() {
            return Err(bad("One of the files is no longer available. Upload it again."));
        }
    }
    sqlx::query("UPDATE channels SET last_message_id = $1 WHERE id = $2").bind(mid).bind(cid).execute(&mut *tx).await?;
    // The author has read their own message.
    sqlx::query(
        "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES ($1,$2,$3,0)
         ON CONFLICT (user_id, channel_id) DO UPDATE SET last_read_id = $3, mention_count = 0",
    )
    .bind(a.user_id)
    .bind(cid)
    .bind(mid)
    .execute(&mut *tx)
    .await?;
    // Mention badges.
    let pinged: Vec<Id> = match &acc.audience {
        Target::Users(u) => u.iter().copied().filter(|x| *x != a.user_id).collect(),
        Target::Server(sid) if mention_everyone => sqlx::query_as::<_, (Id,)>("SELECT user_id FROM server_members WHERE server_id = $1 AND user_id <> $2")
            .bind(sid)
            .bind(a.user_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|r| r.0)
            .collect(),
        Target::Server(_) => mentions.iter().copied().filter(|x| *x != a.user_id).collect(),
    };
    if !pinged.is_empty() {
        sqlx::query(
            "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count)
             SELECT u, $2, 0, 1 FROM unnest($1::bigint[]) AS u
             ON CONFLICT (user_id, channel_id) DO UPDATE SET mention_count = read_states.mention_count + 1",
        )
        .bind(&pinged)
        .bind(cid)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let mut msg = models::message(&st.db, mid).await?;
    msg.nonce = b.nonce.map(|n| n.chars().take(64).collect());
    st.hub.dispatch(&acc.audience, "message_create", &msg);
    st.hub.dispatch(&Target::Users(vec![a.user_id]), "read_state_update", &json!({ "channel_id": cid, "last_read_id": mid, "mention_count": 0 }));
    embeds::spawn(st.clone(), mid, content, acc.audience.clone());
    Ok(Json(msg))
}

#[derive(Deserialize)]
pub struct Edit {
    content: String,
}

pub async fn edit(State(st): State<AppState>, a: Auth, Path((cid, mid)): Path<(Id, Id)>, Json(b): Json<Edit>) -> ApiResult<Json<Message>> {
    st.limiter.check("send", &a.user_id.to_string(), 10.0, 2.0).map_err(ApiError::RateLimited)?;
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    let row: MessageRow = sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE id = $1 AND channel_id = $2")).bind(mid).bind(cid).fetch_one(&st.db).await?;
    if row.author_id != a.user_id {
        return Err(ApiError::Forbidden("You can only edit your own messages"));
    }
    let content = b.content.trim().to_string();
    if content.chars().count() > MAX_LEN {
        return Err(bad(format!("Messages can be up to {MAX_LEN} characters")));
    }
    let has_files: (i64,) = sqlx::query_as("SELECT count(*) FROM attachments WHERE message_id = $1").bind(mid).fetch_one(&st.db).await?;
    if content.is_empty() && has_files.0 == 0 {
        return Err(bad("Messages can't be empty. Delete it instead."));
    }
    let (ids, _) = parse_mentions(&content);
    let mut mentions = valid_mentions(&st, &acc, ids).await?;
    for m in row.mentions.iter() {
        // Keep the reply ping.
        if !mentions.contains(m) && row.reply_to_id.is_some() && !content.contains(&format!("<@{m}>")) {
            let is_reply_author: Option<(Id,)> = sqlx::query_as("SELECT id FROM messages WHERE id = $1 AND author_id = $2").bind(row.reply_to_id).bind(m).fetch_optional(&st.db).await?;
            if is_reply_author.is_some() {
                mentions.push(*m);
            }
        }
    }
    sqlx::query("UPDATE messages SET content = $1, mentions = $2, edited_at = now(), embeds = '[]' WHERE id = $3")
        .bind(&content)
        .bind(&mentions)
        .bind(mid)
        .execute(&st.db)
        .await?;
    let msg = models::message(&st.db, mid).await?;
    st.hub.dispatch(&acc.audience, "message_update", &msg);
    embeds::spawn(st.clone(), mid, content, acc.audience.clone());
    Ok(Json(msg))
}

pub async fn delete(State(st): State<AppState>, a: Auth, Path((cid, mid)): Path<(Id, Id)>) -> ApiResult<Json<Value>> {
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    let author: (Id,) = sqlx::query_as("SELECT author_id FROM messages WHERE id = $1 AND channel_id = $2").bind(mid).bind(cid).fetch_one(&st.db).await?;
    if author.0 != a.user_id {
        acc.require(perms::MANAGE_MESSAGES)?;
    }
    let keys: Vec<(String,)> = sqlx::query_as("SELECT storage_key FROM attachments WHERE message_id = $1").bind(mid).fetch_all(&st.db).await?;
    sqlx::query("DELETE FROM messages WHERE id = $1").bind(mid).execute(&st.db).await?;
    if acc.channel.last_message_id == Some(mid) {
        sqlx::query("UPDATE channels SET last_message_id = (SELECT max(id) FROM messages WHERE channel_id = $1) WHERE id = $1").bind(cid).execute(&st.db).await?;
    }
    st.hub.dispatch(&acc.audience, "message_delete", &json!({ "id": mid, "channel_id": cid }));
    let store = st.store.clone();
    tokio::spawn(async move {
        for (k,) in keys {
            let _ = store.delete(&object_store::path::Path::from(k.as_str())).await;
        }
    });
    Ok(Json(json!({})))
}

pub fn valid_emoji(e: &str) -> bool {
    !e.is_empty()
        && e.len() <= 32
        && e.chars().count() <= 10
        && e.chars().any(|c| !c.is_ascii())
        && !e.chars().any(|c| c.is_ascii_alphabetic() || c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '&' | '"' | '\''))
}

pub async fn react(State(st): State<AppState>, a: Auth, Path((cid, mid, emoji)): Path<(Id, Id, String)>) -> ApiResult<Json<Value>> {
    st.limiter.check("react", &a.user_id.to_string(), 20.0, 4.0).map_err(ApiError::RateLimited)?;
    if !valid_emoji(&emoji) {
        return Err(bad("Unknown emoji"));
    }
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    let _: (Id,) = sqlx::query_as("SELECT id FROM messages WHERE id = $1 AND channel_id = $2").bind(mid).bind(cid).fetch_one(&st.db).await?;
    let existing: (i64, bool) = sqlx::query_as("SELECT count(DISTINCT emoji), bool_or(emoji = $2) IS TRUE FROM reactions WHERE message_id = $1")
        .bind(mid)
        .bind(&emoji)
        .fetch_one(&st.db)
        .await?;
    // Adding a brand-new emoji needs ADD_REACTIONS; joining an existing one doesn't.
    if !existing.1 {
        acc.require(perms::ADD_REACTIONS)?;
        if existing.0 >= 20 {
            return Err(bad("This message has the most reactions it can hold"));
        }
    }
    let r = sqlx::query("INSERT INTO reactions (message_id, user_id, emoji) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING")
        .bind(mid)
        .bind(a.user_id)
        .bind(&emoji)
        .execute(&st.db)
        .await?;
    if r.rows_affected() > 0 {
        st.hub.dispatch(&acc.audience, "reaction_add", &json!({ "message_id": mid, "channel_id": cid, "user_id": a.user_id, "emoji": emoji }));
    }
    Ok(Json(json!({})))
}

pub async fn unreact(State(st): State<AppState>, a: Auth, Path((cid, mid, emoji)): Path<(Id, Id, String)>) -> ApiResult<Json<Value>> {
    let acc = access::channel(&st.db, cid, a.user_id).await?;
    let r = sqlx::query("DELETE FROM reactions WHERE message_id = $1 AND user_id = $2 AND emoji = $3 AND message_id IN (SELECT id FROM messages WHERE channel_id = $4)")
        .bind(mid)
        .bind(a.user_id)
        .bind(&emoji)
        .bind(cid)
        .execute(&st.db)
        .await?;
    if r.rows_affected() > 0 {
        st.hub.dispatch(&acc.audience, "reaction_remove", &json!({ "message_id": mid, "channel_id": cid, "user_id": a.user_id, "emoji": emoji }));
    }
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct Ack {
    message_id: Id,
}

pub async fn ack(State(st): State<AppState>, a: Auth, Path(cid): Path<Id>, Json(b): Json<Ack>) -> ApiResult<Json<Value>> {
    access::channel(&st.db, cid, a.user_id).await?;
    let rs: models::ReadState = sqlx::query_as(
        "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES ($1,$2,$3,0)
         ON CONFLICT (user_id, channel_id) DO UPDATE SET last_read_id = GREATEST(read_states.last_read_id, $3), mention_count = 0
         RETURNING channel_id, last_read_id, mention_count",
    )
    .bind(a.user_id)
    .bind(cid)
    .bind(b.message_id)
    .fetch_one(&st.db)
    .await?;
    st.hub.dispatch(&Target::Users(vec![a.user_id]), "read_state_update", &rs);
    Ok(Json(json!(rs)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mentions() {
        let (ids, ev) = parse_mentions("hi <@123> and <@456> <@123> `@everyone`");
        assert_eq!(ids, vec![Id(123), Id(456)]);
        assert!(!ev);
        assert!(parse_mentions("hey @everyone!").1);
        assert!(!parse_mentions("me@everyone.com").1);
    }
    #[test]
    fn emoji() {
        assert!(valid_emoji("👍"));
        assert!(valid_emoji("👨‍👩‍👧"));
        assert!(!valid_emoji("abc"));
        assert!(!valid_emoji("<script>"));
    }
}
