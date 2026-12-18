//! Mosh SFU: WebSocket signaling + a str0m media engine on one UDP port.

mod engine;
mod token;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use engine::{Cmd, Engine, Out};
use serde::Deserialize;
use str0m::change::{SdpAnswer, SdpOffer};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

#[derive(Clone)]
struct App {
    secret: Arc<Vec<u8>>,
    engine: UnboundedSender<Cmd>,
}

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mosh_sfu=info,str0m=warn".into()),
        )
        .try_init();

    let secret = std::env::var("SFU_SECRET").unwrap_or_default();
    if secret.len() < 16 {
        anyhow::bail!("SFU_SECRET must be set (at least 16 characters, same value as the API)");
    }
    let http_port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8081);
    let udp_port: u16 = std::env::var("SFU_UDP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(50000);
    // Where the UDP socket binds (Fly.io needs "fly-global-services").
    let bind_host = std::env::var("SFU_UDP_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    // The address browsers are told to send media to.
    let public_ip: IpAddr = match std::env::var("SFU_PUBLIC_IP") {
        Ok(ip) if !ip.is_empty() => ip.parse()?,
        _ => detect_ip().unwrap_or(IpAddr::from([127, 0, 0, 1])),
    };
    let public = SocketAddr::new(public_ip, udp_port);

    let socket = tokio::net::UdpSocket::bind((bind_host.as_str(), udp_port)).await?;
    tracing::info!("media on udp {} (advertised as {public})", socket.local_addr()?);

    let (tx, rx) = unbounded_channel();
    tokio::spawn(Engine::new(socket, public).run(rx));

    let app = App { secret: Arc::new(secret.into_bytes()), engine: tx };
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws))
        .route("/admin/kick", post(admin_kick))
        .route("/admin/mute", post(admin_mute))
        .route("/admin/stats", get(admin_stats))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", http_port)).await?;
    tracing::info!("signaling on http {}", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}

/// The machine's outbound IP, used when SFU_PUBLIC_IP is unset (good for LAN dev).
fn detect_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip())
}

fn admin_ok(app: &App, headers: &HeaderMap) -> bool {
    let want = format!("Bearer {}", String::from_utf8_lossy(&app.secret));
    headers.get("authorization").and_then(|v| v.to_str().ok()).is_some_and(|v| {
        v.len() == want.len() && v.bytes().zip(want.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
    })
}

#[derive(Deserialize)]
struct KickBody {
    user_id: String,
    room: Option<String>,
}

async fn admin_kick(State(app): State<App>, headers: HeaderMap, Json(b): Json<KickBody>) -> StatusCode {
    if !admin_ok(&app, &headers) {
        return StatusCode::UNAUTHORIZED;
    }
    let _ = app.engine.send(Cmd::Kick { user: b.user_id, room: b.room });
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct MuteBody {
    user_id: String,
    muted: bool,
}

async fn admin_mute(State(app): State<App>, headers: HeaderMap, Json(b): Json<MuteBody>) -> StatusCode {
    if !admin_ok(&app, &headers) {
        return StatusCode::UNAUTHORIZED;
    }
    let _ = app.engine.send(Cmd::ServerMute { user: b.user_id, muted: b.muted });
    StatusCode::NO_CONTENT
}

async fn admin_stats(State(app): State<App>, headers: HeaderMap) -> axum::response::Response {
    if !admin_ok(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let _ = app.engine.send(Cmd::Stats { reply: tx });
    match rx.await {
        Ok(v) => Json(v).into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn ws(State(app): State<App>, up: WebSocketUpgrade) -> impl IntoResponse {
    up.on_upgrade(move |s| session(app, s))
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum In {
    Join {
        token: String,
        sdp: String,
        #[serde(default)]
        sources: HashMap<String, String>,
    },
    Answer { sdp: String },
    Layer { user_id: String, source: String, layer: String },
    Ping { n: u64 },
}

async fn session(app: App, mut ws: WebSocket) {
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let (out_tx, mut out_rx) = unbounded_channel::<Out>();
    let mut joined = false;

    loop {
        tokio::select! {
            msg = ws.recv() => {
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => continue,
                };
                let Ok(m) = serde_json::from_str::<In>(&text) else {
                    let _ = ws.send(Message::Close(None)).await;
                    break;
                };
                match m {
                    In::Join { token, sdp, sources } if !joined => {
                        let Some(claims) = token::verify(&app.secret, &token) else {
                            let _ = ws.send(Message::Text(r#"{"t":"close","reason":"bad_token"}"#.into())).await;
                            break;
                        };
                        let Ok(offer) = SdpOffer::from_sdp_string(&sdp) else {
                            let _ = ws.send(Message::Text(r#"{"t":"close","reason":"bad_offer"}"#.into())).await;
                            break;
                        };
                        joined = true;
                        let _ = app.engine.send(Cmd::Join {
                            conn, room: claims.r, user: claims.u, offer, sources, out: out_tx.clone(),
                        });
                    }
                    In::Answer { sdp } if joined => {
                        if let Ok(answer) = SdpAnswer::from_sdp_string(&sdp) {
                            let _ = app.engine.send(Cmd::Answer { conn, answer });
                        }
                    }
                    In::Layer { user_id, source, layer } if joined => {
                        let _ = app.engine.send(Cmd::Layer { conn, user: user_id, source, layer });
                    }
                    In::Ping { n } => {
                        let _ = ws.send(Message::Text(format!(r#"{{"t":"pong","n":{n}}}"#).into())).await;
                    }
                    _ => {}
                }
            }
            out = out_rx.recv() => {
                let Some(out) = out else { break };
                let close = matches!(out, Out::Close { .. });
                let text = serde_json::to_string(&out).unwrap_or_default();
                if ws.send(Message::Text(text.into())).await.is_err() || close {
                    break;
                }
            }
        }
    }
    let _ = app.engine.send(Cmd::Leave { conn });
}
