//! Who may do what, and who should hear about it.
use crate::error::{ApiError, ApiResult};
use crate::gateway::hub::Target;
use crate::id::Id;
use crate::models::{self, Channel, KIND_DM, KIND_GROUP_DM};
use crate::perms::{self, MemberPerms};
use sqlx::PgPool;

pub async fn member_perms(db: &PgPool, server_id: Id, user_id: Id) -> ApiResult<MemberPerms> {
    let row: Option<(Id, i64, i32, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT s.owner_id,
                COALESCE(bit_or(r.permissions), 0)::bigint,
                COALESCE(max(r.position), 0)::int,
                m.muted_until
         FROM server_members m
         JOIN servers s ON s.id = m.server_id
         LEFT JOIN roles r ON r.server_id = m.server_id
              AND (r.id = m.server_id OR r.id IN (SELECT role_id FROM member_roles mr WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id))
         WHERE m.server_id = $1 AND m.user_id = $2
         GROUP BY s.owner_id, m.muted_until",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let (owner, bits, top, muted_until) = row.ok_or(ApiError::NotFound)?;
    let is_owner = owner == user_id;
    Ok(MemberPerms {
        bits: if is_owner || bits & perms::ADMINISTRATOR != 0 { perms::ALL } else { bits },
        is_owner,
        top_position: if is_owner { i32::MAX } else { top },
        muted: muted_until.map(|t| t > chrono::Utc::now()).unwrap_or(false),
    })
}

pub async fn require(db: &PgPool, server_id: Id, user_id: Id, p: i64) -> ApiResult<MemberPerms> {
    let mp = member_perms(db, server_id, user_id).await?;
    if !mp.has(p) {
        return Err(ApiError::Forbidden("You don't have permission to do that"));
    }
    Ok(mp)
}

pub struct ChannelAccess {
    pub channel: Channel,
    /// None for DMs: every recipient can read, send, react and attach.
    pub perms: Option<MemberPerms>,
    pub audience: Target,
}

impl ChannelAccess {
    pub fn can(&self, p: i64) -> bool {
        match &self.perms {
            Some(mp) => mp.has(p),
            None => !matches!(p, perms::MANAGE_MESSAGES | perms::MANAGE_CHANNELS | perms::MENTION_EVERYONE),
        }
    }
    pub fn require(&self, p: i64) -> ApiResult<()> {
        if self.can(p) { Ok(()) } else { Err(ApiError::Forbidden("You don't have permission to do that")) }
    }
    pub fn muted(&self) -> bool {
        self.perms.map(|p| p.muted && !p.has(perms::MUTE_MEMBERS)).unwrap_or(false)
    }
}

pub async fn channel(db: &PgPool, channel_id: Id, user_id: Id) -> ApiResult<ChannelAccess> {
    let channel = models::channel(db, channel_id).await?;
    match channel.server_id {
        Some(sid) => {
            let perms = member_perms(db, sid, user_id).await?;
            Ok(ChannelAccess { channel, perms: Some(perms), audience: Target::Server(sid) })
        }
        None => {
            if channel.kind != KIND_DM && channel.kind != KIND_GROUP_DM {
                return Err(ApiError::NotFound);
            }
            let rec = models::recipient_ids(db, channel_id).await?;
            if !rec.contains(&user_id) {
                return Err(ApiError::NotFound);
            }
            Ok(ChannelAccess { channel, perms: None, audience: Target::Users(rec) })
        }
    }
}

/// Everyone who should hear about a user's presence or profile change.
pub async fn related_users(db: &PgPool, user_id: Id) -> ApiResult<Vec<Id>> {
    let rows: Vec<(Id,)> = sqlx::query_as(
        "SELECT user_id FROM server_members WHERE server_id IN (SELECT server_id FROM server_members WHERE user_id = $1)
         UNION
         SELECT user_id FROM channel_recipients WHERE channel_id IN (SELECT channel_id FROM channel_recipients WHERE user_id = $1)
         UNION SELECT $1",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}
