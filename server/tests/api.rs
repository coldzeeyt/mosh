mod common;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};

#[tokio::test]
async fn register_login_and_profile() {
    let app = spawn().await;
    let name = unique("alice");
    let r = app.http.post(format!("{}/api/auth/register", app.base)).json(&json!({ "username": name, "password": "short" })).send().await.unwrap();
    assert_eq!(r.status(), 400);
    let r = app.http.post(format!("{}/api/auth/register", app.base)).json(&json!({ "username": name, "display_name": "Alice", "password": "long enough pw" })).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r = app.http.post(format!("{}/api/auth/register", app.base)).json(&json!({ "username": name.to_uppercase(), "password": "long enough pw" })).send().await.unwrap();
    assert_eq!(r.status(), 409, "usernames are case-insensitive");

    let r = app.http.post(format!("{}/api/auth/login", app.base)).json(&json!({ "username": name, "password": "wrong password" })).send().await.unwrap();
    assert_eq!(r.status(), 400);
    let v: Value = app.http.post(format!("{}/api/auth/login", app.base)).json(&json!({ "username": name, "password": "long enough pw" })).send().await.unwrap().json().await.unwrap();
    let token = v["token"].as_str().unwrap();
    let me: Value = app.http.get(format!("{}/api/users/@me", app.base)).bearer_auth(token).send().await.unwrap().json().await.unwrap();
    assert_eq!(me["display_name"], "Alice");

    let r = app.http.get(format!("{}/api/users/@me", app.base)).bearer_auth("nope").send().await.unwrap();
    assert_eq!(r.status(), 401);

    // Logout invalidates the token.
    app.http.post(format!("{}/api/auth/logout", app.base)).bearer_auth(token).send().await.unwrap();
    let r = app.http.get(format!("{}/api/users/@me", app.base)).bearer_auth(token).send().await.unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn server_invite_and_realtime_messages() {
    let app = spawn().await;
    let alice = app.register("alice").await;
    let bob = app.register("bob").await;
    let (sid, general) = app.make_server(&alice).await;

    let mut ga = app.gateway(&alice).await;
    assert_eq!(ga.ready["servers"].as_array().unwrap().len(), 1);
    let mut gb = app.gateway(&bob).await;
    assert_eq!(gb.ready["servers"].as_array().unwrap().len(), 0);

    // Invite preview + join.
    let inv = app.post(&alice, &format!("/servers/{sid}/invites"), json!({ "max_uses": 5 })).await;
    let code = inv["code"].as_str().unwrap();
    let pv = app.get(&bob, &format!("/invites/{code}")).await;
    assert_eq!(pv["member_count"], 1);
    app.post(&bob, &format!("/invites/{code}"), json!({})).await;
    let created = gb.expect("server_create").await;
    assert_eq!(created["id"], sid);
    // The joiner learns who is already online.
    let p = loop {
        let p = gb.expect("presence_update").await;
        if p["user_id"] == alice.id { break p; }
    };
    assert_eq!(p["status"], "online");
    let added = ga.expect("member_add").await;
    assert_eq!(added["user"]["id"], bob.id);

    // Bob sends a message mentioning Alice; Alice receives it live.
    let msg = app.post(&bob, &format!("/channels/{general}/messages"), json!({ "content": format!("hi <@{}> **bold**", alice.id), "nonce": "n1" })).await;
    assert_eq!(msg["nonce"], "n1");
    let got = ga.expect("message_create").await;
    assert_eq!(got["id"], msg["id"]);
    assert_eq!(got["mentions"][0], alice.id);
    assert_eq!(got["author"]["id"], bob.id);

    // Alice has a mention badge until she acks.
    let rs = app.get(&alice, "/users/@me/read-states").await;
    let entry = rs.as_array().unwrap().iter().find(|r| r["channel_id"] == general).unwrap().clone();
    assert_eq!(entry["mention_count"], 1);
    app.post(&alice, &format!("/channels/{general}/ack"), json!({ "message_id": msg["id"] })).await;
    let upd = ga.expect("read_state_update").await;
    assert_eq!(upd["mention_count"], 0);

    // Reply, edit, react, delete.
    let reply = app.post(&alice, &format!("/channels/{general}/messages"), json!({ "content": "hello back", "reply_to_id": msg["id"] })).await;
    assert_eq!(reply["reply_to"]["id"], msg["id"]);
    assert!(reply["mentions"].as_array().unwrap().iter().any(|m| m == &json!(bob.id)), "reply pings the author");
    gb.expect("message_create").await;

    let edited = app.patch(&bob, &format!("/channels/{general}/messages/{}", msg["id"].as_str().unwrap()), json!({ "content": "edited" })).await;
    assert!(edited["edited_at"].is_string());
    assert_eq!(ga.expect("message_update").await["content"], "edited");
    let (s, _) = app.req(&alice, Method::PATCH, &format!("/channels/{general}/messages/{}", msg["id"].as_str().unwrap()), Some(json!({ "content": "x" }))).await;
    assert_eq!(s, 403, "can't edit others' messages");

    let emoji = urlencode("👍");
    app.put(&alice, &format!("/channels/{general}/messages/{}/reactions/{emoji}", msg["id"].as_str().unwrap())).await;
    let ra = gb.expect("reaction_add").await;
    assert_eq!(ra["emoji"], "👍");
    let hist = app.get(&bob, &format!("/channels/{general}/messages")).await;
    let m = hist.as_array().unwrap().iter().find(|m| m["id"] == msg["id"]).unwrap();
    assert_eq!(m["reactions"][0]["user_ids"][0], alice.id);
    let (s, _) = app.req(&alice, Method::PUT, &format!("/channels/{general}/messages/{}/reactions/abc", msg["id"].as_str().unwrap()), None).await;
    assert_eq!(s, 400);

    let (s, _) = app.req(&alice, Method::DELETE, &format!("/channels/{general}/messages/{}", msg["id"].as_str().unwrap()), None).await;
    assert!(s < 300, "owner can delete others' messages");
    assert_eq!(gb.expect("message_delete").await["id"], msg["id"]);

    // Typing goes to the other user only.
    ga.send("typing_start", json!({ "channel_id": general })).await;
    let t = gb.expect("typing_start").await;
    assert_eq!(t["user_id"], alice.id);
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

#[tokio::test]
async fn history_paginates_by_id() {
    let app = spawn().await;
    let a = app.register("pager").await;
    let (_, ch) = app.make_server(&a).await;
    let mut ids = vec![];
    for i in 0..75 {
        let m = app.post(&a, &format!("/channels/{ch}/messages"), json!({ "content": format!("m{i}") })).await;
        ids.push(m["id"].as_str().unwrap().to_string());
    }
    let page1 = app.get(&a, &format!("/channels/{ch}/messages?limit=50")).await;
    let p1 = page1.as_array().unwrap();
    assert_eq!(p1.len(), 50);
    assert_eq!(p1.last().unwrap()["content"], "m74");
    assert_eq!(p1[0]["content"], "m25");
    let before = p1[0]["id"].as_str().unwrap();
    let page2 = app.get(&a, &format!("/channels/{ch}/messages?limit=50&before={before}")).await;
    let p2 = page2.as_array().unwrap();
    assert_eq!(p2.len(), 25);
    assert_eq!(p2[0]["content"], "m0");
    assert_eq!(p2.last().unwrap()["content"], "m24");
    let after = app.get(&a, &format!("/channels/{ch}/messages?limit=10&after={}", ids[70])).await;
    assert_eq!(after.as_array().unwrap().len(), 4);
    let around = app.get(&a, &format!("/channels/{ch}/messages?limit=10&around={}", ids[40])).await;
    let ar = around.as_array().unwrap();
    assert_eq!(ar.len(), 10);
    assert!(ar.iter().any(|m| m["content"] == "m40"));
}

#[tokio::test]
async fn roles_permissions_kick_ban_timeout() {
    let app = spawn().await;
    let owner = app.register("own").await;
    let modu = app.register("mod").await;
    let pleb = app.register("pleb").await;
    let (sid, general) = app.make_server(&owner).await;
    app.join(&owner, &sid, &modu).await;
    app.join(&owner, &sid, &pleb).await;

    // Regular members can't manage channels or kick.
    let (s, _) = app.req(&pleb, Method::POST, &format!("/servers/{sid}/channels"), Some(json!({ "name": "x" }))).await;
    assert_eq!(s, 403);
    let (s, _) = app.req(&pleb, Method::DELETE, &format!("/servers/{sid}/members/{}", modu.id), None).await;
    assert_eq!(s, 403);

    // Give mod a role with kick/ban/mute/manage channels.
    let perms = (1 << 2) | (1 << 4) | (1 << 5) | (1 << 6);
    let role = app.post(&owner, &format!("/servers/{sid}/roles"), json!({ "name": "Mods", "permissions": perms })).await;
    app.patch(&owner, &format!("/servers/{sid}/members/{}", modu.id), json!({ "roles": [role["id"]] })).await;
    let ch = app.post(&modu, &format!("/servers/{sid}/channels"), json!({ "name": "Mod Talk" })).await;
    assert_eq!(ch["name"], "mod-talk");

    // Mod can't grant permissions they lack (MANAGE_ROLES) nor act on the owner.
    let (s, _) = app.req(&modu, Method::POST, &format!("/servers/{sid}/roles"), Some(json!({ "name": "x" }))).await;
    assert_eq!(s, 403);
    let (s, _) = app.req(&modu, Method::DELETE, &format!("/servers/{sid}/members/{}", owner.id), None).await;
    assert_eq!(s, 403);

    // Timeout blocks sending.
    let until = (chrono::Utc::now() + chrono::Duration::minutes(5)).to_rfc3339();
    app.patch(&modu, &format!("/servers/{sid}/members/{}", pleb.id), json!({ "muted_until": until })).await;
    let (s, _) = app.req(&pleb, Method::POST, &format!("/channels/{general}/messages"), Some(json!({ "content": "hi" }))).await;
    assert_eq!(s, 403);
    app.patch(&modu, &format!("/servers/{sid}/members/{}", pleb.id), json!({ "muted_until": null })).await;
    app.post(&pleb, &format!("/channels/{general}/messages"), json!({ "content": "hi" })).await;

    // Pleb removed from the server can't read anymore.
    let mut gp = app.gateway(&pleb).await;
    app.req(&modu, Method::PUT, &format!("/servers/{sid}/bans/{}", pleb.id), Some(json!({ "reason": "spam" }))).await;
    assert_eq!(gp.expect("server_delete").await["id"], sid);
    let (s, _) = app.req(&pleb, Method::GET, &format!("/channels/{general}/messages"), None).await;
    assert_eq!(s, 404);
    // Banned users can't rejoin.
    let inv = app.post(&owner, &format!("/servers/{sid}/invites"), json!({})).await;
    let (s, _) = app.req(&pleb, Method::POST, &format!("/invites/{}", inv["code"].as_str().unwrap()), Some(json!({}))).await;
    assert_eq!(s, 403);
    let bans = app.get(&modu, &format!("/servers/{sid}/bans")).await;
    assert_eq!(bans[0]["reason"], "spam");

    // Messages sent before removal don't leak events afterwards.
    app.post(&owner, &format!("/channels/{general}/messages"), json!({ "content": "secret" })).await;
    gp.expect_none("message_create", 400).await;

    // Only the owner can delete the server; leaving works for others.
    let (s, _) = app.req(&modu, Method::DELETE, &format!("/servers/{sid}"), None).await;
    assert_eq!(s, 403);
    app.delete(&modu, &format!("/servers/{sid}/members/@me")).await;
    app.delete(&owner, &format!("/servers/{sid}")).await;
}

#[tokio::test]
async fn dms_and_group_dms() {
    let app = spawn().await;
    let a = app.register("dma").await;
    let b = app.register("dmb").await;
    let c = app.register("dmc").await;
    let mut gb = app.gateway(&b).await;

    let found = app.get(&a, &format!("/users/lookup?username={}", b.username.to_uppercase())).await;
    assert_eq!(found["id"], b.id);

    let dm = app.post(&a, "/dms", json!({ "recipient_ids": [b.id] })).await;
    assert_eq!(dm["kind"], 3);
    let again = app.post(&a, "/dms", json!({ "recipient_ids": [b.id] })).await;
    assert_eq!(dm["id"], again["id"], "DMs are reused");
    gb.expect("channel_create").await;
    let cid = dm["id"].as_str().unwrap();
    app.post(&a, &format!("/channels/{cid}/messages"), json!({ "content": "psst" })).await;
    assert_eq!(gb.expect("message_create").await["content"], "psst");
    let (s, _) = app.req(&c, Method::GET, &format!("/channels/{cid}/messages"), None).await;
    assert_eq!(s, 404);
    // DMs count as mentions for the recipient.
    let rs = app.get(&b, "/users/@me/read-states").await;
    assert_eq!(rs.as_array().unwrap().iter().find(|r| r["channel_id"] == cid).unwrap()["mention_count"], 1);

    let group = app.post(&a, "/dms", json!({ "recipient_ids": [b.id, c.id] })).await;
    assert_eq!(group["kind"], 4);
    assert_eq!(group["recipients"].as_array().unwrap().len(), 3);
    let gid = group["id"].as_str().unwrap();
    app.delete(&c, &format!("/channels/{gid}/recipients/@me")).await;
    let (s, _) = app.req(&c, Method::GET, &format!("/channels/{gid}/messages"), None).await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn presence_follows_connections() {
    let app = spawn().await;
    let a = app.register("pa").await;
    let b = app.register("pb").await;
    let (sid, _) = app.make_server(&a).await;
    app.join(&a, &sid, &b).await;
    let mut ga = app.gateway(&a).await;
    let gb = app.gateway(&b).await;
    let p = loop {
        let p = ga.expect("presence_update").await;
        if p["user_id"] == b.id { break p; }
    };
    assert_eq!(p["status"], "online");
    assert!(gb.ready["presences"].as_array().unwrap().iter().any(|p| p["user_id"] == a.id));
    let mut gb = gb;
    gb.send("presence_update", json!({ "status": "dnd" })).await;
    assert_eq!(ga.expect("presence_update").await["status"], "dnd");
    drop(gb);
    let p = ga.expect("presence_update").await;
    assert_eq!(p["status"], "offline");
}

#[tokio::test]
async fn uploads_and_attachments() {
    let app = spawn().await;
    let a = app.register("up").await;
    let (_, ch) = app.make_server(&a).await;
    // 1x1 PNG
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4,
        0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0D, 0x0A, 0x2D, 0xB4, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(png.clone()).file_name("dot.png").mime_str("image/png").unwrap());
    let att: Value = app.http.post(format!("{}/api/attachments", app.base)).bearer_auth(&a.token).multipart(form).send().await.unwrap().json().await.unwrap();
    assert_eq!(att["width"], 1);
    let msg = app.post(&a, &format!("/channels/{ch}/messages"), json!({ "content": "", "attachment_ids": [att["id"]] })).await;
    let url = msg["attachments"][0]["url"].as_str().unwrap();
    let body = app.http.get(format!("{}{url}", app.base)).send().await.unwrap();
    assert_eq!(body.headers()["content-type"], "image/png");
    assert_eq!(body.bytes().await.unwrap().to_vec(), png);
    // Can't reuse an attachment.
    let (s, _) = app.req(&a, Method::POST, &format!("/channels/{ch}/messages"), Some(json!({ "content": "again", "attachment_ids": [att["id"]] }))).await;
    assert_eq!(s, 400);

    // Avatar upload updates the profile.
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(png).file_name("me.png").mime_str("image/png").unwrap());
    let me: Value = app.http.post(format!("{}/api/users/@me/avatar", app.base)).bearer_auth(&a.token).multipart(form).send().await.unwrap().json().await.unwrap();
    assert!(me["avatar"].as_str().unwrap().starts_with("/files/avatars/"));

    // Too large.
    let big = vec![0u8; 3 * 1024 * 1024];
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(big).file_name("big.bin"));
    let r = app.http.post(format!("{}/api/attachments", app.base)).bearer_auth(&a.token).multipart(form).send().await.unwrap();
    assert!(r.status() == 413 || r.status() == 400, "{}", r.status());
}

#[tokio::test]
async fn link_previews_arrive_as_updates() {
    let app = spawn().await;
    let a = app.register("lp").await;
    let (_, ch) = app.make_server(&a).await;
    // A tiny page to preview.
    let page = axum::Router::new().route(
        "/article",
        axum::routing::get(|| async {
            axum::response::Html(r#"<html><head><title>Fallback</title><meta property="og:title" content="A fine article"><meta property="og:description" content="About things."></head></html>"#)
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, page).await.unwrap() });
    let mut g = app.gateway(&a).await;
    app.post(&a, &format!("/channels/{ch}/messages"), json!({ "content": format!("look http://{addr}/article") })).await;
    let upd = g.expect("message_update").await;
    assert_eq!(upd["embeds"][0]["title"], "A fine article");
    assert_eq!(upd["embeds"][0]["description"], "About things.");
}

#[tokio::test]
async fn gateway_rejects_bad_token() {
    use futures::{SinkExt, StreamExt};
    let app = spawn().await;
    let (mut ws, _) = tokio_tungstenite::connect_async(&app.ws).await.unwrap();
    next_json(&mut ws).await;
    ws.send(tokio_tungstenite::tungstenite::Message::Text(json!({ "op": "identify", "d": { "token": "bad" } }).to_string().into())).await.unwrap();
    match ws.next().await {
        Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(f)))) => assert_eq!(u16::from(f.code), 4001),
        other => panic!("expected close, got {other:?}"),
    }
}

#[tokio::test]
async fn sending_is_rate_limited() {
    let app = spawn_with(1.0).await;
    let a = app.register("rl").await;
    let (_, ch) = app.make_server(&a).await;
    let mut limited = false;
    for i in 0..20 {
        let (s, v) = app.req(&a, Method::POST, &format!("/channels/{ch}/messages"), Some(json!({ "content": format!("{i}") }))).await;
        if s == 429 {
            assert!(v["retry_after_ms"].as_u64().unwrap() > 0);
            limited = true;
            break;
        }
    }
    assert!(limited);
}
