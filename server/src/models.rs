//! Wire types and the queries that build them.
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgExecutor, PgPool};
use std::collections::HashMap;

use crate::error::ApiResult;
use crate::id::Id;

pub const KIND_TEXT: i16 = 0;
pub const KIND_VOICE: i16 = 1;
pub const KIND_CATEGORY: i16 = 2;
pub const KIND_DM: i16 = 3;
pub const KIND_GROUP_DM: i16 = 4;

pub fn file_url(key: &Option<String>) -> Option<String> {
    key.as_ref().map(|k| format!("/files/{k}"))
}

#[derive(FromRow, Clone)]
pub struct UserRow {
    pub id: Id,
    pub username: String,
    pub display_name: String,
    pub avatar_key: Option<String>,
    pub status: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct User {
    pub id: Id,
    pub username: String,
    pub display_name: String,
    pub avatar: Option<String>,
}

impl From<&UserRow> for User {
    fn from(r: &UserRow) -> Self {
        User { id: r.id, username: r.username.clone(), display_name: r.display_name.clone(), avatar: file_url(&r.avatar_key) }
    }
}

/// The caller's own user, with private fields.
#[derive(Serialize)]
pub struct SelfUser {
    #[serde(flatten)]
    pub user: User,
    pub status: String,
}

impl From<&UserRow> for SelfUser {
    fn from(r: &UserRow) -> Self {
        SelfUser { user: r.into(), status: r.status.clone() }
    }
}

const USER_COLS: &str = "id, username, display_name, avatar_key, status";

pub async fn user_row(db: impl PgExecutor<'_>, id: Id) -> ApiResult<UserRow> {
    Ok(sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = $1")).bind(id).fetch_one(db).await?)
}

pub async fn users_by_ids(db: &PgPool, ids: &[Id]) -> ApiResult<HashMap<Id, User>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<UserRow> = sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = ANY($1)"))
        .bind(ids)
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(|r| (r.id, User::from(r))).collect())
}

#[derive(Serialize, FromRow, Clone, Debug)]
pub struct Role {
    pub id: Id,
    pub server_id: Id,
    pub name: String,
    pub color: i32,
    pub permissions: i64,
    pub position: i32,
    pub hoist: bool,
}

pub async fn roles_for(db: &PgPool, server_ids: &[Id]) -> ApiResult<Vec<Role>> {
    Ok(sqlx::query_as("SELECT id, server_id, name, color, permissions, position, hoist FROM roles WHERE server_id = ANY($1) ORDER BY position DESC, id")
        .bind(server_ids)
        .fetch_all(db)
        .await?)
}

#[derive(Serialize, Clone, Debug)]
pub struct Member {
    pub server_id: Id,
    pub user: User,
    pub nickname: Option<String>,
    pub roles: Vec<Id>,
    pub joined_at: DateTime<Utc>,
    pub muted_until: Option<DateTime<Utc>>,
}

#[derive(FromRow)]
struct MemberRow {
    server_id: Id,
    user_id: Id,
    nickname: Option<String>,
    joined_at: DateTime<Utc>,
    muted_until: Option<DateTime<Utc>>,
    roles: Vec<Id>,
    username: String,
    display_name: String,
    avatar_key: Option<String>,
}

pub async fn members_for(db: &PgPool, server_ids: &[Id], user: Option<Id>) -> ApiResult<Vec<Member>> {
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.server_id, m.user_id, m.nickname, m.joined_at, m.muted_until,
                COALESCE(array_agg(mr.role_id) FILTER (WHERE mr.role_id IS NOT NULL), '{}') AS roles,
                u.username, u.display_name, u.avatar_key
         FROM server_members m
         JOIN users u ON u.id = m.user_id
         LEFT JOIN member_roles mr ON mr.server_id = m.server_id AND mr.user_id = m.user_id
         WHERE m.server_id = ANY($1) AND ($2::bigint IS NULL OR m.user_id = $2)
         GROUP BY m.server_id, m.user_id, u.id
         ORDER BY m.joined_at",
    )
    .bind(server_ids)
    .bind(user)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Member {
            server_id: r.server_id,
            user: User { id: r.user_id, username: r.username, display_name: r.display_name, avatar: file_url(&r.avatar_key) },
            nickname: r.nickname,
            roles: r.roles,
            joined_at: r.joined_at,
            muted_until: r.muted_until,
        })
        .collect())
}

pub async fn member(db: &PgPool, server_id: Id, user_id: Id) -> ApiResult<Member> {
    members_for(db, &[server_id], Some(user_id)).await?.pop().ok_or(crate::error::ApiError::NotFound)
}

#[derive(Serialize, FromRow, Clone, Debug)]
pub struct Channel {
    pub id: Id,
    pub server_id: Option<Id>,
    pub kind: i16,
    pub name: String,
    pub topic: String,
    pub parent_id: Option<Id>,
    pub position: i32,
    pub owner_id: Option<Id>,
    pub last_message_id: Option<Id>,
    pub bitrate: i32,
    pub user_limit: i32,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipients: Option<Vec<User>>,
}

pub const CHANNEL_COLS: &str = "id, server_id, kind, name, topic, parent_id, position, owner_id, last_message_id, bitrate, user_limit";

pub async fn channel(db: impl PgExecutor<'_>, id: Id) -> ApiResult<Channel> {
    Ok(sqlx::query_as(&format!("SELECT {CHANNEL_COLS} FROM channels WHERE id = $1")).bind(id).fetch_one(db).await?)
}

pub async fn channels_for(db: &PgPool, server_ids: &[Id]) -> ApiResult<Vec<Channel>> {
    Ok(sqlx::query_as(&format!("SELECT {CHANNEL_COLS} FROM channels WHERE server_id = ANY($1) ORDER BY position, id")).bind(server_ids).fetch_all(db).await?)
}

pub async fn recipient_ids(db: impl PgExecutor<'_>, channel_id: Id) -> ApiResult<Vec<Id>> {
    let rows: Vec<(Id,)> = sqlx::query_as("SELECT user_id FROM channel_recipients WHERE channel_id = $1").bind(channel_id).fetch_all(db).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// DM / group DM channels of a user, with recipients filled in.
pub async fn dms_for(db: &PgPool, user_id: Id, only: Option<Id>) -> ApiResult<Vec<Channel>> {
    let mut chans: Vec<Channel> = sqlx::query_as(&format!(
        "SELECT {CHANNEL_COLS} FROM channels WHERE id IN (SELECT channel_id FROM channel_recipients WHERE user_id = $1)
         AND ($2::bigint IS NULL OR id = $2) ORDER BY COALESCE(last_message_id, id) DESC"
    ))
    .bind(user_id)
    .bind(only)
    .fetch_all(db)
    .await?;
    let ids: Vec<Id> = chans.iter().map(|c| c.id).collect();
    let rows: Vec<(Id, Id)> = sqlx::query_as("SELECT channel_id, user_id FROM channel_recipients WHERE channel_id = ANY($1)").bind(&ids).fetch_all(db).await?;
    let uids: Vec<Id> = rows.iter().map(|r| r.1).collect();
    let users = users_by_ids(db, &uids).await?;
    for c in chans.iter_mut() {
        c.recipients = Some(rows.iter().filter(|r| r.0 == c.id).filter_map(|r| users.get(&r.1).cloned()).collect());
    }
    Ok(chans)
}

#[derive(Serialize, FromRow, Clone, Debug)]
pub struct Server {
    pub id: Id,
    pub name: String,
    #[sqlx(rename = "icon_key")]
    #[serde(skip)]
    pub icon_key: Option<String>,
    #[sqlx(skip)]
    pub icon: Option<String>,
    pub owner_id: Id,
}

pub async fn server(db: impl PgExecutor<'_>, id: Id) -> ApiResult<Server> {
    let mut s: Server = sqlx::query_as("SELECT id, name, icon_key, owner_id FROM servers WHERE id = $1").bind(id).fetch_one(db).await?;
    s.icon = file_url(&s.icon_key);
    Ok(s)
}

/// A server with everything the client needs to render it.
#[derive(Serialize)]
pub struct FullServer {
    #[serde(flatten)]
    pub server: Server,
    pub channels: Vec<Channel>,
    pub roles: Vec<Role>,
    pub members: Vec<Member>,
}

pub async fn full_servers(db: &PgPool, ids: &[Id]) -> ApiResult<Vec<FullServer>> {
    let mut servers: Vec<Server> = sqlx::query_as("SELECT id, name, icon_key, owner_id FROM servers WHERE id = ANY($1) ORDER BY id")
        .bind(ids)
        .fetch_all(db)
        .await?;
    let channels = channels_for(db, ids).await?;
    let roles = roles_for(db, ids).await?;
    let members = members_for(db, ids, None).await?;
    Ok(servers
        .drain(..)
        .map(|mut s| {
            s.icon = file_url(&s.icon_key);
            FullServer {
                channels: channels.iter().filter(|c| c.server_id == Some(s.id)).cloned().collect(),
                roles: roles.iter().filter(|r| r.server_id == s.id).cloned().collect(),
                members: members.iter().filter(|m| m.server_id == s.id).cloned().collect(),
                server: s,
            }
        })
        .collect())
}

#[derive(Serialize, FromRow, Clone, Debug)]
pub struct Attachment {
    pub id: Id,
    #[serde(skip)]
    pub message_id: Option<Id>,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    #[serde(skip)]
    pub storage_key: String,
    #[sqlx(skip)]
    pub url: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Reaction {
    pub emoji: String,
    pub user_ids: Vec<Id>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ReplyPreview {
    pub id: Id,
    pub author: Option<User>,
    pub content: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Message {
    pub id: Id,
    pub channel_id: Id,
    pub author: User,
    pub content: String,
    pub reply_to: Option<ReplyPreview>,
    pub reply_to_id: Option<Id>,
    pub mentions: Vec<Id>,
    pub mention_everyone: bool,
    pub embeds: serde_json::Value,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<Reaction>,
    pub edited_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
}

#[derive(FromRow, Clone)]
pub struct MessageRow {
    pub id: Id,
    pub channel_id: Id,
    pub author_id: Id,
    pub content: String,
    pub reply_to_id: Option<Id>,
    pub mentions: Vec<Id>,
    pub mention_everyone: bool,
    pub embeds: serde_json::Value,
    pub edited_at: Option<DateTime<Utc>>,
}

pub const MESSAGE_COLS: &str = "id, channel_id, author_id, content, reply_to_id, mentions, mention_everyone, embeds, edited_at";

/// Turn raw rows into full messages, batching the lookups.
pub async fn hydrate(db: &PgPool, rows: Vec<MessageRow>) -> ApiResult<Vec<Message>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let ids: Vec<Id> = rows.iter().map(|r| r.id).collect();
    let reply_ids: Vec<Id> = rows.iter().filter_map(|r| r.reply_to_id).collect();
    let replies: Vec<MessageRow> = if reply_ids.is_empty() {
        vec![]
    } else {
        sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE id = ANY($1)")).bind(&reply_ids).fetch_all(db).await?
    };
    let mut uids: Vec<Id> = rows.iter().map(|r| r.author_id).collect();
    uids.extend(replies.iter().map(|r| r.author_id));
    let users = users_by_ids(db, &uids).await?;

    let mut atts: Vec<Attachment> = sqlx::query_as(
        "SELECT id, message_id, filename, content_type, size, storage_key, width, height FROM attachments WHERE message_id = ANY($1) ORDER BY id",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    for a in atts.iter_mut() {
        a.url = format!("/files/{}", a.storage_key);
    }
    let reacts: Vec<(Id, String, Vec<Id>)> = sqlx::query_as(
        "SELECT message_id, emoji, array_agg(user_id ORDER BY created_at) FROM reactions WHERE message_id = ANY($1)
         GROUP BY message_id, emoji ORDER BY min(created_at)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let author = users.get(&r.author_id).cloned().unwrap_or(User {
                id: r.author_id,
                username: "deleted".into(),
                display_name: "Deleted user".into(),
                avatar: None,
            });
            let reply_to = r.reply_to_id.map(|rid| match replies.iter().find(|m| m.id == rid) {
                Some(m) => ReplyPreview { id: rid, author: users.get(&m.author_id).cloned(), content: m.content.chars().take(200).collect() },
                None => ReplyPreview { id: rid, author: None, content: String::new() },
            });
            Message {
                id: r.id,
                channel_id: r.channel_id,
                author,
                content: r.content,
                reply_to,
                reply_to_id: r.reply_to_id,
                mentions: r.mentions,
                mention_everyone: r.mention_everyone,
                embeds: r.embeds,
                attachments: atts.iter().filter(|a| a.message_id == Some(r.id)).cloned().collect(),
                reactions: reacts
                    .iter()
                    .filter(|x| x.0 == r.id)
                    .map(|x| Reaction { emoji: x.1.clone(), user_ids: x.2.clone() })
                    .collect(),
                edited_at: r.edited_at,
                created_at: r.id.created_at(),
                nonce: None,
            }
        })
        .collect())
}

pub async fn message(db: &PgPool, id: Id) -> ApiResult<Message> {
    let row: MessageRow = sqlx::query_as(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE id = $1")).bind(id).fetch_one(db).await?;
    Ok(hydrate(db, vec![row]).await?.pop().unwrap())
}

#[derive(Serialize, FromRow)]
pub struct ReadState {
    pub channel_id: Id,
    pub last_read_id: Id,
    pub mention_count: i32,
}

#[derive(Serialize, FromRow)]
pub struct Invite {
    pub code: String,
    pub server_id: Id,
    pub inviter_id: Id,
    pub max_uses: i32,
    pub uses: i32,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}
