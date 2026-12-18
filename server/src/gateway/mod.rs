pub mod hub;

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use crate::access;
use crate::id::Id;
use crate::models;
use crate::perms;
use crate::state::AppState;
use hub::{frame, Target};

pub const HEARTBEAT_MS: u64 = 30_000;
const HEARTBEAT_GRACE: Duration = Duration::from_millis(HEARTBEAT_MS * 2 + 15_000);

#[derive(Deserialize)]
#[serde(tag = "op", content = "d", rename_all = "snake_case")]
enum ClientFrame {
    Identify { token: String },
    Heartbeat {},
    PresenceUpdate { status: Option<String>, afk: Option<bool> },
    TypingStart { channel_id: Id },
}

pub async fn upgrade(ws: WebSocketUpgrade, State(st): State<AppState>) -> Response {
    ws.max_message_size(64 * 1024).on_upgrade(move |socket| run(socket, st))
}

fn close(code: u16, reason: &'static str) -> WsMessage {
    WsMessage::Close(Some(axum::extract::ws::CloseFrame { code, reason: reason.into() }))
}

async fn run(socket: WebSocket, st: AppState) {
    let (mut sink, mut stream) = socket.split();
    if sink.send(WsMessage::Text(frame("hello", &json!({ "heartbeat_interval": HEARTBEAT_MS })))).await.is_err() {
        return;
    }

    // 1. Identify.
    let user_id = match tokio::time::timeout(Duration::from_secs(15), stream.next()).await {
        Ok(Some(Ok(WsMessage::Text(t)))) => match serde_json::from_str::<ClientFrame>(&t) {
            Ok(ClientFrame::Identify { token }) => match crate::auth::user_for_token(&st, &token).await {
                Ok(u) => u,
                Err(_) => {
                    let _ = sink.send(close(4001, "Invalid token")).await;
                    return;
                }
            },
            _ => {
                let _ = sink.send(close(4001, "Identify first")).await;
                return;
            }
        },
        _ => return,
    };

    // 2. Build READY before registering so we never send events ahead of it.
    let (tx, mut rx) = mpsc::channel::<hub::Frame>(512);
    let ready = match build_ready(&st, user_id).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(?e, "ready failed");
            let _ = sink.send(close(1011, "Server error")).await;
            return;
        }
    };
    let before = st.hub.presence(user_id);
    let conn_id = st.hub.register(user_id, ready.1, ready.2.clone(), tx);
    let mut ready_v = ready.0;
    // Presences are read after registering so our own entry is correct.
    fill_presences(&st, &mut ready_v);
    if sink.send(WsMessage::Text(frame("ready", &ready_v))).await.is_err() {
        st.hub.unregister(conn_id);
        return;
    }
    if st.hub.presence(user_id) != before {
        broadcast_presence(&st, user_id).await;
    }

    // 3. Pump.
    let mut last_seen = Instant::now();
    let mut ticker = tokio::time::interval(Duration::from_secs(5));
    let rl_key = format!("{conn_id}");
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Some(f) => if sink.send(WsMessage::Text(f)).await.is_err() { break },
                None => { let _ = sink.send(close(4009, "Too slow")).await; break }
            },
            incoming = stream.next() => {
                let Some(Ok(msg)) = incoming else { break };
                last_seen = Instant::now();
                let text = match msg {
                    WsMessage::Text(t) => t,
                    WsMessage::Close(_) => break,
                    _ => continue,
                };
                if st.limiter.check("gateway", &rl_key, 30.0, 2.0).is_err() {
                    let _ = sink.send(close(4008, "Rate limited")).await;
                    break;
                }
                match serde_json::from_str::<ClientFrame>(&text) {
                    Ok(ClientFrame::Heartbeat {}) => {
                        if sink.send(WsMessage::Text(frame("heartbeat_ack", &json!({})))).await.is_err() { break }
                    }
                    Ok(ClientFrame::PresenceUpdate { status, afk }) => {
                        let before = st.hub.presence(user_id);
                        if let Some(s) = status.filter(|s| matches!(s.as_str(), "online" | "idle" | "dnd" | "invisible")) {
                            let _ = sqlx::query("UPDATE users SET status = $1 WHERE id = $2").bind(&s).bind(user_id).execute(&st.db).await;
                            st.hub.set_chosen(user_id, &s);
                        }
                        if let Some(a) = afk { st.hub.set_afk(conn_id, a); }
                        if st.hub.presence(user_id) != before { broadcast_presence(&st, user_id).await; }
                    }
                    Ok(ClientFrame::TypingStart { channel_id }) => {
                        if let Ok(acc) = access::channel(&st.db, channel_id, user_id).await {
                            if acc.can(perms::SEND_MESSAGES) {
                                st.hub.send(&acc.audience, frame("typing_start", &json!({ "channel_id": channel_id, "user_id": user_id })), Some(user_id));
                            }
                        }
                    }
                    Ok(ClientFrame::Identify { .. }) => {}
                    Err(_) => { let _ = sink.send(close(4000, "Bad frame")).await; break }
                }
            }
            _ = ticker.tick() => {
                if last_seen.elapsed() > HEARTBEAT_GRACE {
                    let _ = sink.send(close(4002, "Heartbeat timeout")).await;
                    break;
                }
            }
        }
    }

    let before = st.hub.presence(user_id);
    st.hub.unregister(conn_id);
    if st.hub.presence(user_id) != before {
        broadcast_presence(&st, user_id).await;
    }
}

/// Tell `to` the current presence of each of `users` (after they start sharing a server or DM).
pub fn send_presences(st: &AppState, to: Id, users: &[Id]) {
    for u in users {
        let status = st.hub.presence(*u);
        if status != "offline" {
            st.hub.dispatch(&Target::Users(vec![to]), "presence_update", &json!({ "user_id": u, "status": status }));
        }
    }
}

pub async fn broadcast_presence(st: &AppState, user_id: Id) {
    let status = st.hub.presence(user_id);
    if let Ok(users) = access::related_users(&st.db, user_id).await {
        st.hub.dispatch(&Target::Users(users), "presence_update", &json!({ "user_id": user_id, "status": status }));
    }
}

async fn build_ready(st: &AppState, user_id: Id) -> crate::error::ApiResult<(serde_json::Value, HashSet<Id>, String)> {
    let me = models::user_row(&st.db, user_id).await?;
    let server_ids: Vec<Id> = sqlx::query_as::<_, (Id,)>("SELECT server_id FROM server_members WHERE user_id = $1")
        .bind(user_id)
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect();
    let servers = models::full_servers(&st.db, &server_ids).await?;
    let dms = models::dms_for(&st.db, user_id, None).await?;
    let read_states: Vec<models::ReadState> =
        sqlx::query_as("SELECT channel_id, last_read_id, mention_count FROM read_states WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(&st.db)
            .await?;
    let v = json!({
        "user": models::SelfUser::from(&me),
        "servers": servers,
        "dms": dms,
        "read_states": read_states,
        "presences": [],
    });
    Ok((v, server_ids.into_iter().collect(), me.status))
}

fn fill_presences(st: &AppState, v: &mut serde_json::Value) {
    let mut ids: HashSet<String> = HashSet::new();
    if let Some(servers) = v["servers"].as_array() {
        for s in servers {
            for m in s["members"].as_array().into_iter().flatten() {
                if let Some(id) = m["user"]["id"].as_str() { ids.insert(id.to_string()); }
            }
        }
    }
    if let Some(dms) = v["dms"].as_array() {
        for c in dms {
            for u in c["recipients"].as_array().into_iter().flatten() {
                if let Some(id) = u["id"].as_str() { ids.insert(id.to_string()); }
            }
        }
    }
    let list: Vec<serde_json::Value> = ids
        .into_iter()
        .filter_map(|s| s.parse::<Id>().ok())
        .map(|id| (id, st.hub.presence(id)))
        .filter(|(_, p)| *p != "offline")
        .map(|(id, p)| json!({ "user_id": id, "status": p }))
        .collect();
    v["presences"] = serde_json::Value::Array(list);
}
