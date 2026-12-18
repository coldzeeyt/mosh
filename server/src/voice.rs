//! Voice state, calls, and credentials for the SFU and TURN.
//!
//! The API is the source of truth for who is in which voice channel. Media
//! itself never touches this process: clients connect to the SFU with a
//! short-lived token signed here.

use base64::engine::general_purpose::{STANDARD as B64STD, URL_SAFE_NO_PAD as B64};
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::access;
use crate::gateway::hub::Target;
use crate::id::Id;
use crate::models::{self, KIND_DM, KIND_GROUP_DM, KIND_VOICE};
use crate::perms;
use crate::state::AppState;

const GRACE: Duration = Duration::from_secs(20);
const RING_FOR: Duration = Duration::from_secs(45);

#[derive(Serialize, Clone, Debug)]
pub struct VoiceState {
    pub user_id: Id,
    pub channel_id: Id,
    pub server_id: Option<Id>,
    /// Which gateway connection owns this voice session.
    pub session_id: String,
    pub self_mute: bool,
    pub self_deaf: bool,
    /// Muted by a moderator (or lacking the Speak permission).
    pub mute: bool,
    pub self_video: bool,
    pub self_stream: bool,
    #[serde(skip)]
    conn: Option<u64>,
    #[serde(skip)]
    epoch: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Call {
    pub channel_id: Id,
    pub ringing: Vec<Id>,
    #[serde(skip)]
    epoch: u64,
}

#[derive(Default)]
struct Inner {
    states: HashMap<Id, VoiceState>,
    calls: HashMap<Id, Call>,
    epoch: u64,
}

#[derive(Default)]
pub struct Voice {
    inner: Mutex<Inner>,
}

#[derive(Deserialize, Debug, Default)]
pub struct Update {
    pub channel_id: Option<Id>,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub self_video: bool,
    #[serde(default)]
    pub self_stream: bool,
    /// Ask for fresh SFU credentials (after a dropped media connection).
    #[serde(default)]
    pub reconnect: bool,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Token the SFU accepts: base64url(json).base64url(hmac_sha256(secret, json_b64)).
/// `video`: whether the user may send camera / screen share (the SFU drops it otherwise).
pub fn sfu_token(secret: &str, user_id: Id, room: Id, video: bool, ttl_secs: i64) -> String {
    let body = B64.encode(json!({ "u": user_id.to_string(), "r": room.to_string(), "v": video, "e": now() + ttl_secs }).to_string());
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(body.as_bytes());
    format!("{body}.{}", B64.encode(mac.finalize().into_bytes()))
}

/// coturn "use-auth-secret" credentials: username = expiry:user, password = base64(hmac_sha1(secret, username)).
pub fn turn_credentials(secret: &str, user_id: Id, ttl_secs: i64) -> (String, String) {
    let username = format!("{}:{}", now() + ttl_secs, user_id);
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(username.as_bytes());
    (username, B64STD.encode(mac.finalize().into_bytes()))
}

pub fn ice_servers(st: &AppState, user_id: Id) -> Value {
    let v = &st.cfg.voice;
    let mut list = vec![];
    if !v.stun_urls.is_empty() {
        list.push(json!({ "urls": v.stun_urls }));
    }
    if let (false, Some(secret)) = (v.turn_urls.is_empty(), &v.turn_secret) {
        let (username, credential) = turn_credentials(secret, user_id, 24 * 3600);
        list.push(json!({ "urls": v.turn_urls, "username": username, "credential": credential }));
    }
    Value::Array(list)
}

async fn audience(st: &AppState, channel_id: Id, server_id: Option<Id>) -> Target {
    match server_id {
        Some(s) => Target::Server(s),
        None => Target::Users(models::recipient_ids(&st.db, channel_id).await.unwrap_or_default()),
    }
}

fn sfu_admin(st: &AppState, path: &'static str, body: Value) {
    let v = &st.cfg.voice;
    let (Some(base), Some(secret)) = (v.sfu_admin_url.clone(), v.sfu_secret.clone()) else { return };
    let http = st.http.clone();
    tokio::spawn(async move {
        let r = http
            .post(format!("{base}{path}"))
            .bearer_auth(secret)
            .header("content-type", "application/json")
            .body(body.to_string())
            .timeout(Duration::from_secs(5))
            .send()
            .await;
        if let Err(e) = r {
            tracing::debug!("sfu admin {path}: {e}");
        }
    });
}

impl Voice {
    pub fn get(&self, user_id: Id) -> Option<VoiceState> {
        self.inner.lock().unwrap().states.get(&user_id).cloned()
    }

    pub fn in_channel(&self, channel_id: Id) -> Vec<Id> {
        self.inner.lock().unwrap().states.values().filter(|s| s.channel_id == channel_id).map(|s| s.user_id).collect()
    }

    /// Voice states and ringing calls visible to a user, for READY.
    pub fn snapshot(&self, server_ids: &[Id], dm_ids: &[Id]) -> (Vec<VoiceState>, Vec<Call>) {
        let g = self.inner.lock().unwrap();
        let states = g
            .states
            .values()
            .filter(|s| s.server_id.map(|sid| server_ids.contains(&sid)).unwrap_or_else(|| dm_ids.contains(&s.channel_id)))
            .cloned()
            .collect();
        let calls = g.calls.values().filter(|c| dm_ids.contains(&c.channel_id)).cloned().collect();
        (states, calls)
    }
}

/// Join, move, change flags or leave. Errors are shown to the user.
pub async fn update(st: &AppState, conn: u64, user_id: Id, u: Update) -> Result<(), String> {
    let Some(cid) = u.channel_id else {
        leave(st, user_id).await;
        return Ok(());
    };
    if !st.cfg.voice.enabled() {
        return Err("Voice isn't set up on this Mosh server yet.".into());
    }
    let acc = access::channel(&st.db, cid, user_id).await.map_err(|_| "You can't join that channel.".to_string())?;
    let ch = &acc.channel;
    if !matches!(ch.kind, KIND_VOICE | KIND_DM | KIND_GROUP_DM) {
        return Err("That isn't a voice channel.".into());
    }
    if !acc.can(perms::CONNECT) {
        return Err("You don't have permission to join this channel.".into());
    }
    let can_stream = acc.can(perms::STREAM);
    let force_mute = !acc.can(perms::SPEAK) || acc.muted();
    let bypass_limit = acc.can(perms::MANAGE_CHANNELS);

    let (prev, state, new_call, call_changed) = {
        let mut g = st.voice.inner.lock().unwrap();
        let prev = g.states.get(&user_id).cloned();
        let moved = prev.as_ref().map(|p| p.channel_id) != Some(cid);
        if moved && ch.user_limit > 0 && !bypass_limit {
            let n = g.states.values().filter(|s| s.channel_id == cid).count() as i32;
            if n >= ch.user_limit {
                return Err("This channel is full.".into());
            }
        }
        g.epoch += 1;
        let epoch = g.epoch;
        let state = VoiceState {
            user_id,
            channel_id: cid,
            server_id: ch.server_id,
            session_id: conn.to_string(),
            self_mute: u.self_mute || u.self_deaf,
            self_deaf: u.self_deaf,
            // A moderator's mute survives flag changes but not a move to another channel.
            mute: force_mute || (!moved && prev.as_ref().is_some_and(|p| p.mute)),
            self_video: u.self_video && can_stream,
            self_stream: u.self_stream && can_stream,
            conn: Some(conn),
            epoch,
        };
        g.states.insert(user_id, state.clone());

        // DM calls ring everyone who isn't in yet.
        let mut new_call = None;
        let mut call_changed = None;
        if ch.server_id.is_none() && moved {
            if let Some(call) = g.calls.get_mut(&cid) {
                if call.ringing.contains(&user_id) {
                    call.ringing.retain(|x| *x != user_id);
                    call_changed = Some(call.clone());
                }
            } else {
                new_call = Some(epoch);
            }
        }
        (prev, state, new_call, call_changed)
    };

    let moved = prev.as_ref().map(|p| p.channel_id) != Some(cid);
    if let Some(p) = prev.as_ref().filter(|_| moved) {
        left_channel(st, p).await;
    }
    st.hub.dispatch(&acc.audience, "voice_state_update", &state);

    if moved || u.reconnect || prev.as_ref().map(|p| p.session_id.as_str()) != Some(state.session_id.as_str()) {
        let v = &st.cfg.voice;
        let token = sfu_token(v.sfu_secret.as_deref().unwrap_or_default(), user_id, cid, can_stream, 600);
        let d = json!({
            "channel_id": cid,
            "endpoint": v.sfu_url,
            "token": token,
            "ice_servers": ice_servers(st, user_id),
            "bitrate": if ch.server_id.is_some() { ch.bitrate } else { 64_000 },
            "video": can_stream,
        });
        st.hub.send_conn(conn, "voice_server", &d);
    }
    if prev.as_ref().map(|p| p.mute) != Some(state.mute) {
        sfu_admin(st, "/admin/mute", json!({ "user_id": user_id.to_string(), "muted": state.mute }));
    }

    if let Some(epoch) = new_call {
        let recipients = models::recipient_ids(&st.db, cid).await.unwrap_or_default();
        let call = {
            let mut g = st.voice.inner.lock().unwrap();
            let inside: Vec<Id> = g.states.values().filter(|s| s.channel_id == cid).map(|s| s.user_id).collect();
            let call = Call { channel_id: cid, ringing: recipients.iter().copied().filter(|r| !inside.contains(r)).collect(), epoch };
            g.calls.insert(cid, call.clone());
            call
        };
        st.hub.dispatch(&Target::Users(recipients), "call_create", &call);
        let st2 = st.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RING_FOR).await;
            stop_ringing(&st2, cid, epoch).await;
        });
    }
    if let Some(call) = call_changed {
        let recipients = models::recipient_ids(&st.db, cid).await.unwrap_or_default();
        st.hub.dispatch(&Target::Users(recipients), "call_update", &call);
    }
    Ok(())
}

async fn stop_ringing(st: &AppState, cid: Id, epoch: u64) {
    let call = {
        let mut g = st.voice.inner.lock().unwrap();
        match g.calls.get_mut(&cid) {
            Some(c) if c.epoch == epoch && !c.ringing.is_empty() => {
                c.ringing.clear();
                Some(c.clone())
            }
            _ => None,
        }
    };
    if let Some(call) = call {
        let recipients = models::recipient_ids(&st.db, cid).await.unwrap_or_default();
        st.hub.dispatch(&Target::Users(recipients), "call_update", &call);
    }
}

/// Tell the old channel's audience the user is gone, and end empty calls.
async fn left_channel(st: &AppState, p: &VoiceState) {
    let target = audience(st, p.channel_id, p.server_id).await;
    st.hub.dispatch(&target, "voice_state_update", &json!({ "user_id": p.user_id, "channel_id": null, "server_id": p.server_id, "session_id": p.session_id }));
    if p.server_id.is_none() {
        let ended = {
            let mut g = st.voice.inner.lock().unwrap();
            let empty = !g.states.values().any(|s| s.channel_id == p.channel_id);
            empty && g.calls.remove(&p.channel_id).is_some()
        };
        if ended {
            st.hub.dispatch(&target, "call_delete", &json!({ "channel_id": p.channel_id }));
        }
    }
}

pub async fn leave(st: &AppState, user_id: Id) {
    let prev = st.voice.inner.lock().unwrap().states.remove(&user_id);
    if let Some(p) = prev {
        left_channel(st, &p).await;
        sfu_admin(st, "/admin/kick", json!({ "user_id": user_id.to_string() }));
    }
}

/// Remove everyone in voice matching a predicate (server deleted, member kicked, ...).
pub async fn leave_where(st: &AppState, f: impl Fn(&VoiceState) -> bool) {
    let users: Vec<Id> = st.voice.inner.lock().unwrap().states.values().filter(|s| f(s)).map(|s| s.user_id).collect();
    for u in users {
        leave(st, u).await;
    }
}

/// The gateway connection that owned a voice session closed. Give it time to come back.
pub fn conn_closed(st: &AppState, conn: u64) {
    let found = {
        let mut g = st.voice.inner.lock().unwrap();
        g.epoch += 1;
        let epoch = g.epoch;
        g.states.values_mut().find(|s| s.conn == Some(conn)).map(|s| {
            s.conn = None;
            s.epoch = epoch;
            (s.user_id, epoch)
        })
    };
    if let Some((user_id, epoch)) = found {
        let st = st.clone();
        tokio::spawn(async move {
            tokio::time::sleep(GRACE).await;
            let still = st.voice.inner.lock().unwrap().states.get(&user_id).is_some_and(|s| s.conn.is_none() && s.epoch == epoch);
            if still {
                leave(&st, user_id).await;
            }
        });
    }
}

/// Stop ringing for one user.
pub async fn decline(st: &AppState, user_id: Id, cid: Id) {
    let call = {
        let mut g = st.voice.inner.lock().unwrap();
        g.calls.get_mut(&cid).filter(|c| c.ringing.contains(&user_id)).map(|c| {
            c.ringing.retain(|x| *x != user_id);
            c.clone()
        })
    };
    if let Some(call) = call {
        let recipients = models::recipient_ids(&st.db, cid).await.unwrap_or_default();
        st.hub.dispatch(&Target::Users(recipients), "call_update", &call);
    }
}

/// Ring the other recipients again (the caller pressed "Ring" in an ongoing call).
pub async fn ring(st: &AppState, user_id: Id, cid: Id) -> Result<(), String> {
    let recipients = models::recipient_ids(&st.db, cid).await.unwrap_or_default();
    if !recipients.contains(&user_id) {
        return Err("You can't ring this conversation.".into());
    }
    let call = {
        let mut g = st.voice.inner.lock().unwrap();
        if g.states.get(&user_id).map(|s| s.channel_id) != Some(cid) {
            return Err("Join the call first.".into());
        }
        g.epoch += 1;
        let epoch = g.epoch;
        let inside: Vec<Id> = g.states.values().filter(|s| s.channel_id == cid).map(|s| s.user_id).collect();
        let call = g.calls.entry(cid).or_insert(Call { channel_id: cid, ringing: vec![], epoch });
        call.epoch = epoch;
        call.ringing = recipients.iter().copied().filter(|r| !inside.contains(r)).collect();
        call.clone()
    };
    st.hub.dispatch(&Target::Users(recipients), "call_update", &call);
    let st2 = st.clone();
    let epoch = call.epoch;
    tokio::spawn(async move {
        tokio::time::sleep(RING_FOR).await;
        stop_ringing(&st2, cid, epoch).await;
    });
    Ok(())
}

/// Moderator mute. Returns false if the user isn't in voice in that server.
pub async fn set_server_mute(st: &AppState, server_id: Id, user_id: Id, mute: bool) -> bool {
    let state = {
        let mut g = st.voice.inner.lock().unwrap();
        match g.states.get_mut(&user_id) {
            Some(s) if s.server_id == Some(server_id) => {
                s.mute = mute;
                Some(s.clone())
            }
            _ => None,
        }
    };
    let Some(state) = state else { return false };
    st.hub.dispatch(&Target::Server(server_id), "voice_state_update", &state);
    sfu_admin(st, "/admin/mute", json!({ "user_id": user_id.to_string(), "muted": mute }));
    true
}
