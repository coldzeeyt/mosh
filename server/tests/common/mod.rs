#![allow(dead_code)]
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

pub struct TestApp {
    pub base: String,
    pub ws: String,
    pub http: reqwest::Client,
}

static N: AtomicU32 = AtomicU32::new(0);

pub fn unique(prefix: &str) -> String {
    let n = N.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() % 1_000_000_000;
    format!("{prefix}{t}{n}")
}

pub async fn spawn() -> TestApp {
    spawn_with(50.0).await
}

pub async fn spawn_with(rate_limit_scale: f64) -> TestApp {
    let db = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://postgres@localhost:5432/mosh_test".into());
    let dir = std::env::temp_dir().join(format!("mosh-test-files-{}", std::process::id()));
    let cfg = mosh_server::config::Config {
        bind: "127.0.0.1:0".into(),
        database_url: db,
        storage: "local".into(),
        storage_dir: dir.to_string_lossy().into(),
        max_upload_bytes: 2 * 1024 * 1024,
        static_dir: None,
        cors_origins: vec![],
        allow_private_previews: true,
        session_days: 1,
        rate_limit_scale,
        voice: mosh_server::config::VoiceConfig {
            sfu_url: Some("ws://127.0.0.1:9/ws".into()),
            sfu_admin_url: Some("http://127.0.0.1:9".into()),
            sfu_secret: Some("test-sfu-secret-0123456789".into()),
            stun_urls: vec![],
            turn_urls: vec!["turn:turn.test:3478".into()],
            turn_secret: Some("turn-secret".into()),
        },
    };
    let st = mosh_server::build_state(cfg).await.expect("state");
    let app = mosh_server::app(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
    });
    TestApp { base: format!("http://{addr}"), ws: format!("ws://{addr}/gateway"), http: reqwest::Client::new() }
}

pub struct User {
    pub token: String,
    pub id: String,
    pub username: String,
}

impl TestApp {
    pub async fn register(&self, prefix: &str) -> User {
        let username = unique(prefix);
        let r: Value = self
            .http
            .post(format!("{}/api/auth/register", self.base))
            .header("x-forwarded-for", unique("10.0."))
            .json(&json!({ "username": username, "password": "correct horse battery" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        User { token: r["token"].as_str().expect("token").into(), id: r["user"]["id"].as_str().unwrap().into(), username }
    }

    pub async fn req(&self, u: &User, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut rb = self.http.request(method, format!("{}/api{path}", self.base)).bearer_auth(&u.token);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let resp = rb.send().await.unwrap();
        let status = resp.status().as_u16();
        let v = resp.json().await.unwrap_or(Value::Null);
        (status, v)
    }

    pub async fn get(&self, u: &User, path: &str) -> Value {
        let (s, v) = self.req(u, reqwest::Method::GET, path, None).await;
        assert!(s < 300, "GET {path} -> {s} {v}");
        v
    }
    pub async fn post(&self, u: &User, path: &str, body: Value) -> Value {
        let (s, v) = self.req(u, reqwest::Method::POST, path, Some(body)).await;
        assert!(s < 300, "POST {path} -> {s} {v}");
        v
    }
    pub async fn patch(&self, u: &User, path: &str, body: Value) -> Value {
        let (s, v) = self.req(u, reqwest::Method::PATCH, path, Some(body)).await;
        assert!(s < 300, "PATCH {path} -> {s} {v}");
        v
    }
    pub async fn put(&self, u: &User, path: &str) -> Value {
        let (s, v) = self.req(u, reqwest::Method::PUT, path, None).await;
        assert!(s < 300, "PUT {path} -> {s} {v}");
        v
    }
    pub async fn delete(&self, u: &User, path: &str) -> Value {
        let (s, v) = self.req(u, reqwest::Method::DELETE, path, None).await;
        assert!(s < 300, "DELETE {path} -> {s} {v}");
        v
    }

    /// Create a server and return (server_id, general text channel id).
    pub async fn make_server(&self, u: &User) -> (String, String) {
        let s = self.post(u, "/servers", json!({ "name": "Test server" })).await;
        let general = s["channels"].as_array().unwrap().iter().find(|c| c["kind"] == 0).unwrap()["id"].as_str().unwrap().to_string();
        (s["id"].as_str().unwrap().to_string(), general)
    }

    pub async fn join(&self, owner: &User, sid: &str, who: &User) {
        let inv = self.post(owner, &format!("/servers/{sid}/invites"), json!({})).await;
        self.post(who, &format!("/invites/{}", inv["code"].as_str().unwrap()), json!({})).await;
    }

    pub async fn gateway(&self, u: &User) -> Gateway {
        let (mut ws, _) = tokio_tungstenite::connect_async(&self.ws).await.unwrap();
        let hello = next_json(&mut ws).await;
        assert_eq!(hello["op"], "hello");
        ws.send(Message::Text(json!({ "op": "identify", "d": { "token": u.token } }).to_string().into())).await.unwrap();
        let ready = next_json(&mut ws).await;
        assert_eq!(ready["op"], "ready", "{ready}");
        Gateway { ws, ready: ready["d"].clone() }
    }
}

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.expect("timed out waiting for frame").unwrap().unwrap();
        if let Message::Text(t) = m {
            return serde_json::from_str(&t).unwrap();
        }
        if let Message::Close(c) = m {
            panic!("closed: {c:?}");
        }
    }
}

pub struct Gateway {
    pub ws: Ws,
    pub ready: Value,
}

impl Gateway {
    /// Wait for the next event with this op (skipping others).
    pub async fn expect(&mut self, op: &str) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let m = tokio::time::timeout(left, self.ws.next()).await.unwrap_or_else(|_| panic!("no {op} event")).unwrap().unwrap();
            if let Message::Text(t) = m {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["op"] == op {
                    return v["d"].clone();
                }
            }
        }
    }

    /// Assert no event with this op arrives within `ms`.
    pub async fn expect_none(&mut self, op: &str, ms: u64) {
        let deadline = tokio::time::Instant::now() + Duration::from_millis(ms);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(left, self.ws.next()).await {
                Err(_) => return,
                Ok(Some(Ok(Message::Text(t)))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    assert_ne!(v["op"], op, "unexpected {op}: {v}");
                }
                Ok(_) => return,
            }
        }
    }

    pub async fn send(&mut self, op: &str, d: Value) {
        self.ws.send(Message::Text(json!({ "op": op, "d": d }).to_string().into())).await.unwrap();
    }
}
