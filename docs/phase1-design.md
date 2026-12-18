# Phase 1 design: schema and gateway

## IDs

Every row id is a 64-bit snowflake made by the API:
`(ms since 2025-01-01) << 22 | worker(10 bits) << 12 | sequence(12 bits)`.
Ids are time-ordered, so message history pages with `?before=<id>` and the
creation time of anything can be read from its id. JSON carries ids as strings
(JavaScript numbers lose precision above 2^53).

## Database schema

Source of truth: `server/migrations/0001_init.sql`.

| Table | Purpose | Key columns |
|---|---|---|
| `users` | accounts | `id`, `username` (unique, case-insensitive), `display_name`, `password_hash` (argon2id), `avatar_key`, `status` (online/idle/dnd/invisible) |
| `sessions` | login tokens | `token_hash` (sha256 of the bearer token), `user_id`, `expires_at` |
| `servers` | communities | `id`, `name`, `icon_key`, `owner_id` |
| `server_members` | membership | (`server_id`, `user_id`), `nickname`, `muted_until` |
| `roles` | permission roles | `id` (the @everyone role's id equals the server id), `server_id`, `name`, `color`, `permissions` (bitfield), `position`, `hoist` |
| `member_roles` | role assignment | (`server_id`, `user_id`, `role_id`) |
| `channels` | all channels | `id`, `server_id` (null for DMs), `kind` (0 text, 1 voice, 2 category, 3 DM, 4 group DM), `name`, `topic`, `parent_id` (category), `position`, `owner_id` (group DM), `last_message_id` |
| `channel_recipients` | DM / group DM members | (`channel_id`, `user_id`) |
| `messages` | chat messages | `id`, `channel_id`, `author_id`, `content`, `reply_to_id`, `mentions` (bigint[]), `mention_everyone`, `embeds` (jsonb link previews), `edited_at` |
| `attachments` | uploaded files | `id`, `message_id` (null until sent), `uploader_id`, `filename`, `content_type`, `size`, `storage_key`, `width`, `height` |
| `reactions` | emoji reactions | (`message_id`, `emoji`, `user_id`) |
| `read_states` | unread + mention badges | (`user_id`, `channel_id`), `last_read_id`, `mention_count` |
| `invites` | invite links | `code`, `server_id`, `inviter_id`, `max_uses`, `uses`, `expires_at` |
| `bans` | server bans | (`server_id`, `user_id`), `reason`, `banned_by` |

Presence (online/idle/dnd/offline) and typing are live state kept in the
gateway's memory, not in the database. Only the status a user picks is stored.

## Permissions bitfield

| Bit | Name | Default for @everyone |
|---|---|---|
| 0 | ADMINISTRATOR (all bits) | |
| 1 | MANAGE_SERVER | |
| 2 | MANAGE_CHANNELS | |
| 3 | MANAGE_ROLES | |
| 4 | KICK_MEMBERS | |
| 5 | BAN_MEMBERS | |
| 6 | MUTE_MEMBERS (timeouts; voice mute in Phase 2) | |
| 7 | CREATE_INVITE | yes |
| 8 | SEND_MESSAGES | yes |
| 9 | MANAGE_MESSAGES (delete other people's) | |
| 10 | ATTACH_FILES | yes |
| 11 | ADD_REACTIONS | yes |
| 12 | MENTION_EVERYONE | |
| 13 | CONNECT (voice) | yes |
| 14 | SPEAK | yes |
| 15 | STREAM (video / go live) | yes |

A member's permissions are the OR of @everyone and every role they hold. The
server owner always has every permission. A member can only manage members and
roles that sit below their own highest role.

## Gateway

One WebSocket at `/gateway`. Every frame is JSON: `{"op": "...", "d": {...}}`.
Writes (sending messages, editing, reacting, creating channels) go through the
REST API; the gateway pushes the resulting events to everyone who should see
them. That keeps one code path for permission checks.

### Client to server

| op | data | notes |
|---|---|---|
| `identify` | `{token}` | first frame; answered with `ready` or close code 4001 |
| `heartbeat` | `{}` | every `heartbeat_interval` ms; answered with `heartbeat_ack` |
| `presence_update` | `{status}` | online / idle / dnd / invisible; idle is also sent automatically after 5 min without input |
| `typing_start` | `{channel_id}` | re-sent every 8 s while typing |

### Server to client

| op | data |
|---|---|
| `hello` | `{heartbeat_interval}` |
| `ready` | `{user, servers[] (with channels, roles, members), dms[], read_states[], presences[]}` |
| `heartbeat_ack` | `{}` |
| `message_create` | full message (author, attachments, reactions, reply preview) |
| `message_update` | full message (edits and link previews arriving later) |
| `message_delete` | `{id, channel_id}` |
| `reaction_add` / `reaction_remove` | `{message_id, channel_id, user_id, emoji}` |
| `typing_start` | `{channel_id, user_id}` |
| `presence_update` | `{user_id, status}` |
| `read_state_update` | `{channel_id, last_read_id, mention_count}` (keeps your other tabs/devices in step) |
| `server_create` / `server_update` / `server_delete` | server object / `{id}` |
| `channel_create` / `channel_update` / `channel_delete` | channel object / `{id, server_id}` |
| `member_add` / `member_update` / `member_remove` | member object / `{server_id, user_id}` |
| `role_create` / `role_update` / `role_delete` | role object / `{id, server_id}` |
| `user_update` | user object (display name, avatar) |

Close codes: 4001 bad token, 4002 heartbeat timeout, 4008 rate limited.

Note: `presence_update` from the client takes `{status?, afk?}`. `status` is the
saved choice; `afk: true` is sent by the client after 5 minutes without input
and makes you show as idle until you're active again.
