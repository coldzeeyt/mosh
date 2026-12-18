mod common;

use base64::Engine;
use common::spawn;
use reqwest::Method;
use serde_json::{json, Value};

fn claims(token: &str) -> Value {
    let body = token.split('.').next().unwrap();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body).unwrap();
    serde_json::from_slice(&raw).unwrap()
}

#[tokio::test]
async fn joining_voice_broadcasts_state_and_issues_credentials() {
    let app = spawn().await;
    let a = app.register("va").await;
    let b = app.register("vb").await;
    let (sid, _) = app.make_server(&a).await;
    app.join(&a, &sid, &b).await;

    let (s, _) = app.req(&a, Method::POST, &format!("/servers/{sid}/channels"), Some(json!({ "name": "Loud", "kind": 1, "bitrate": 200000 }))).await;
    assert_eq!(s, 400, "bitrate above 128 kbps is refused");
    let vc = app.post(&a, &format!("/servers/{sid}/channels"), json!({ "name": "Lounge", "kind": 1, "bitrate": 96000 })).await;
    assert_eq!(vc["bitrate"], 96000);
    let vid = vc["id"].as_str().unwrap();

    let mut ga = app.gateway(&a).await;
    let mut gb = app.gateway(&b).await;
    assert_eq!(ga.ready["voice_enabled"], true);

    ga.send("voice_state_update", json!({ "channel_id": vid, "self_mute": false, "self_deaf": false })).await;
    let vs = ga.expect("voice_server").await;
    assert_eq!(vs["channel_id"], vid);
    assert_eq!(vs["bitrate"], 96000);
    assert_eq!(vs["video"], true);
    let c = claims(vs["token"].as_str().unwrap());
    assert_eq!(c["u"], a.id.as_str());
    assert_eq!(c["r"], vid);
    assert_eq!(c["v"], true);
    let turn = &vs["ice_servers"][0];
    assert!(turn["username"].as_str().unwrap().ends_with(&format!(":{}", a.id)));
    assert!(!turn["credential"].as_str().unwrap().is_empty());

    let st = gb.expect("voice_state_update").await;
    assert_eq!(st["user_id"], a.id.as_str());
    assert_eq!(st["channel_id"], vid);

    // A late joiner sees who is already in voice.
    let gc = app.gateway(&b).await;
    let states = gc.ready["voice_states"].as_array().unwrap();
    assert!(states.iter().any(|s| s["user_id"] == a.id.as_str() && s["channel_id"] == vid));

    // Flag changes don't issue new credentials.
    ga.send("voice_state_update", json!({ "channel_id": vid, "self_mute": true, "self_deaf": false })).await;
    let st = gb.expect("voice_state_update").await;
    assert_eq!(st["self_mute"], true);
    ga.expect_none("voice_server", 300).await;

    // Moderator mute, then leave.
    gb.send("voice_state_update", json!({ "channel_id": vid })).await;
    gb.expect("voice_server").await;
    app.patch(&a, &format!("/servers/{sid}/members/{}/voice", b.id), json!({ "mute": true })).await;
    loop {
        let st = ga.expect("voice_state_update").await;
        if st["user_id"] == b.id.as_str() && st["mute"] == true {
            break;
        }
    }
    let (s, _) = app.req(&b, Method::PATCH, &format!("/servers/{sid}/members/{}/voice", a.id), Some(json!({ "mute": true }))).await;
    assert_eq!(s, 403, "members can't mute the owner");

    ga.send("voice_state_update", json!({ "channel_id": null })).await;
    loop {
        let st = gb.expect("voice_state_update").await;
        if st["user_id"] == a.id.as_str() {
            assert!(st["channel_id"].is_null());
            break;
        }
    }
}

#[tokio::test]
async fn user_limit_and_text_channels_are_enforced() {
    let app = spawn().await;
    let a = app.register("la").await;
    let b = app.register("lb").await;
    let (sid, general) = app.make_server(&a).await;
    app.join(&a, &sid, &b).await;
    let vc = app.post(&a, &format!("/servers/{sid}/channels"), json!({ "name": "Duo", "kind": 1, "user_limit": 1 })).await;
    let vid = vc["id"].as_str().unwrap();
    let mut ga = app.gateway(&a).await;
    let mut gb = app.gateway(&b).await;

    gb.send("voice_state_update", json!({ "channel_id": general })).await;
    assert!(gb.expect("voice_error").await["message"].as_str().unwrap().contains("voice channel"));

    ga.send("voice_state_update", json!({ "channel_id": vid })).await;
    ga.expect("voice_server").await;
    gb.send("voice_state_update", json!({ "channel_id": vid })).await;
    assert!(gb.expect("voice_error").await["message"].as_str().unwrap().contains("full"));
}

#[tokio::test]
async fn dm_calls_ring_and_end() {
    let app = spawn().await;
    let a = app.register("ca").await;
    let b = app.register("cb").await;
    let dm = app.post(&a, "/dms", json!({ "recipient_ids": [b.id] })).await;
    let cid = dm["id"].as_str().unwrap();
    let mut ga = app.gateway(&a).await;
    let mut gb = app.gateway(&b).await;

    ga.send("voice_state_update", json!({ "channel_id": cid })).await;
    ga.expect("voice_server").await;
    let call = gb.expect("call_create").await;
    assert_eq!(call["channel_id"], cid);
    assert_eq!(call["ringing"], json!([b.id]));

    // Declining stops the ring for that person.
    gb.send("call_decline", json!({ "channel_id": cid })).await;
    let call = ga.expect("call_update").await;
    assert_eq!(call["ringing"], json!([]));
    gb.expect("call_update").await;

    // Ring again, then answer by joining.
    ga.send("call_ring", json!({ "channel_id": cid })).await;
    assert_eq!(gb.expect("call_update").await["ringing"], json!([b.id]));
    ga.expect("call_update").await;
    gb.send("voice_state_update", json!({ "channel_id": cid })).await;
    gb.expect("voice_server").await;
    assert_eq!(ga.expect("call_update").await["ringing"], json!([]));

    // Hanging up: the call ends when the last person leaves.
    ga.send("voice_state_update", json!({ "channel_id": null })).await;
    gb.expect_none("call_delete", 300).await;
    gb.send("voice_state_update", json!({ "channel_id": null })).await;
    assert_eq!(ga.expect("call_delete").await["channel_id"], cid);
}

#[tokio::test]
async fn kicked_members_leave_voice() {
    let app = spawn().await;
    let a = app.register("ka").await;
    let b = app.register("kb").await;
    let (sid, _) = app.make_server(&a).await;
    app.join(&a, &sid, &b).await;
    let vc = app.post(&a, &format!("/servers/{sid}/channels"), json!({ "name": "Room", "kind": 1 })).await;
    let vid = vc["id"].as_str().unwrap();
    let mut ga = app.gateway(&a).await;
    let mut gb = app.gateway(&b).await;
    gb.send("voice_state_update", json!({ "channel_id": vid })).await;
    gb.expect("voice_server").await;
    ga.expect("voice_state_update").await;
    app.delete(&a, &format!("/servers/{sid}/members/{}", b.id)).await;
    let st = ga.expect("voice_state_update").await;
    assert_eq!(st["user_id"], b.id.as_str());
    assert!(st["channel_id"].is_null());
}

#[tokio::test]
async fn camera_and_streaming_need_the_stream_permission() {
    let app = spawn().await;
    let a = app.register("sa").await;
    let b = app.register("sb").await;
    let (sid, _) = app.make_server(&a).await;
    app.join(&a, &sid, &b).await;
    let vc = app.post(&a, &format!("/servers/{sid}/channels"), json!({ "name": "Stage", "kind": 1 })).await;
    let vid = vc["id"].as_str().unwrap();
    let mut ga = app.gateway(&a).await;
    let mut gb = app.gateway(&b).await;

    // With the default permissions, camera and Go Live show for everyone.
    gb.send("voice_state_update", json!({ "channel_id": vid, "self_video": true, "self_stream": true })).await;
    let vs = gb.expect("voice_server").await;
    assert_eq!(vs["video"], true);
    let st = ga.expect("voice_state_update").await;
    assert_eq!((st["self_video"].clone(), st["self_stream"].clone()), (json!(true), json!(true)));

    // Take STREAM away from @everyone (its id is the server id).
    let without_stream = mosh_server::perms::DEFAULT_EVERYONE & !mosh_server::perms::STREAM;
    let (s, _) = app
        .req(&a, Method::PATCH, &format!("/servers/{sid}/roles/{sid}"), Some(json!({ "permissions": without_stream })))
        .await;
    assert_eq!(s, 200);
    // Rejoining issues credentials without video, and the flags are dropped.
    gb.send("voice_state_update", json!({ "channel_id": vid, "self_video": true, "self_stream": true, "reconnect": true })).await;
    let vs = gb.expect("voice_server").await;
    assert_eq!(vs["video"], false);
    assert_eq!(claims(vs["token"].as_str().unwrap())["v"], false);
    loop {
        let st = ga.expect("voice_state_update").await;
        if st["user_id"] == b.id.as_str() {
            assert_eq!(st["self_video"], false);
            assert_eq!(st["self_stream"], false);
            break;
        }
    }
}
