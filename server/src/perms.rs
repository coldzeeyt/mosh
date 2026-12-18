//! Permission bitfield.
pub const ADMINISTRATOR: i64 = 1 << 0;
pub const MANAGE_SERVER: i64 = 1 << 1;
pub const MANAGE_CHANNELS: i64 = 1 << 2;
pub const MANAGE_ROLES: i64 = 1 << 3;
pub const KICK_MEMBERS: i64 = 1 << 4;
pub const BAN_MEMBERS: i64 = 1 << 5;
pub const MUTE_MEMBERS: i64 = 1 << 6;
pub const CREATE_INVITE: i64 = 1 << 7;
pub const SEND_MESSAGES: i64 = 1 << 8;
pub const MANAGE_MESSAGES: i64 = 1 << 9;
pub const ATTACH_FILES: i64 = 1 << 10;
pub const ADD_REACTIONS: i64 = 1 << 11;
pub const MENTION_EVERYONE: i64 = 1 << 12;
pub const CONNECT: i64 = 1 << 13;
pub const SPEAK: i64 = 1 << 14;
pub const STREAM: i64 = 1 << 15;

pub const ALL: i64 = (1 << 16) - 1;
pub const DEFAULT_EVERYONE: i64 =
    CREATE_INVITE | SEND_MESSAGES | ATTACH_FILES | ADD_REACTIONS | CONNECT | SPEAK | STREAM;

/// Resolved permissions of one member in one server.
#[derive(Debug, Clone, Copy)]
pub struct MemberPerms {
    pub bits: i64,
    pub is_owner: bool,
    /// Position of the member's highest role (@everyone = 0). Owner = i32::MAX.
    pub top_position: i32,
    pub muted: bool,
}

impl MemberPerms {
    pub fn has(&self, p: i64) -> bool {
        self.is_owner || self.bits & ADMINISTRATOR != 0 || self.bits & p == p
    }
}
