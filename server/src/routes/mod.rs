pub mod auth;
pub mod dms;
pub mod files;
pub mod invites;
pub mod messages;
pub mod servers;
pub mod users;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde_json::json;

use crate::state::AppState;

pub fn api(max_upload: usize) -> Router<AppState> {
    Router::new()
        .route("/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/users/@me", get(users::me).patch(users::patch_me))
        .route("/users/@me/avatar", post(users::upload_avatar))
        .route("/users/@me/read-states", get(users::read_states))
        .route("/users/lookup", get(users::lookup))
        .route("/users/{id}", get(users::get_user))
        .route("/servers", post(servers::create))
        .route("/servers/{sid}", get(servers::get).patch(servers::patch).delete(servers::delete))
        .route("/servers/{sid}/icon", post(servers::upload_icon))
        .route("/servers/{sid}/members", get(servers::members))
        .route("/servers/{sid}/members/@me", delete(servers::leave))
        .route("/servers/{sid}/members/{uid}", patch(servers::patch_member).delete(servers::kick))
        .route("/servers/{sid}/members/{uid}/voice", patch(servers::voice_mute).delete(servers::voice_disconnect))
        .route("/servers/{sid}/bans", get(servers::bans))
        .route("/servers/{sid}/bans/{uid}", put(servers::ban).delete(servers::unban))
        .route("/servers/{sid}/roles", post(servers::create_role))
        .route("/servers/{sid}/roles/{rid}", patch(servers::patch_role).delete(servers::delete_role))
        .route("/servers/{sid}/channels", post(servers::create_channel))
        .route("/servers/{sid}/invites", get(invites::list).post(invites::create))
        .route("/invites/{code}", get(invites::preview).post(invites::accept).delete(invites::delete))
        .route("/channels/{cid}", patch(servers::patch_channel).delete(servers::delete_channel))
        .route("/channels/{cid}/messages", get(messages::list).post(messages::send))
        .route("/channels/{cid}/messages/{mid}", patch(messages::edit).delete(messages::delete))
        .route("/channels/{cid}/messages/{mid}/reactions/{emoji}", put(messages::react).delete(messages::unreact))
        .route("/channels/{cid}/ack", post(messages::ack))
        .route("/channels/{cid}/recipients/@me", delete(dms::leave))
        .route("/channels/{cid}/recipients/{uid}", put(dms::add_recipient))
        .route("/dms", post(dms::open))
        .route("/attachments", post(files::upload_attachment).layer(DefaultBodyLimit::max(max_upload + 64 * 1024)))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
}
