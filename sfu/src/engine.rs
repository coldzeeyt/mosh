//! The media engine: one UDP socket (plus optional ICE-TCP), many `str0m::Rtc` instances, packets
//! forwarded between peers in the same room. No decoding, mixing or transcoding.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use str0m::bwe::Bitrate;
use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::media::{Direction, KeyframeRequestKind, MediaData, MediaKind, MediaTime, Mid, Rid};
use str0m::net::{Protocol, Receive, TcpType};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::tcp::TcpEvent;

pub type ConnId = u64;

/// Commands from signaling tasks and the admin API.
pub enum Cmd {
    Join {
        conn: ConnId,
        room: String,
        user: String,
        offer: SdpOffer,
        sources: HashMap<String, String>,
        /// May send camera / screen share.
        video: bool,
        out: UnboundedSender<Out>,
    },
    Answer { conn: ConnId, answer: SdpAnswer },
    Leave { conn: ConnId },
    /// Viewer asks for a simulcast layer of a remote video ("h", "m", "l").
    Layer { conn: ConnId, user: String, source: String, layer: String },
    Kick { user: String, room: Option<String> },
    ServerMute { user: String, muted: bool },
    Stats { reply: tokio::sync::oneshot::Sender<serde_json::Value> },
}

/// Messages back to one signaling connection.
#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Out {
    Answer { sdp: String },
    Offer { sdp: String, tracks: Vec<TrackInfo> },
    Close { reason: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackInfo {
    pub mid: String,
    pub user_id: String,
    pub source: String,
    pub kind: &'static str,
}

const LAYERS: [&str; 3] = ["h", "m", "l"];

struct TrackIn {
    mid: Mid,
    kind: MediaKind,
    source: String,
    active: bool,
    /// Last time media arrived on each simulcast layer (None = no simulcast).
    seen: HashMap<Option<Rid>, Instant>,
    last_kf_req: HashMap<Option<Rid>, Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OutState {
    ToOpen,
    Negotiating(Mid),
    Open(Mid),
    ToStop(Mid),
    NegotiatingStop(Mid),
}

struct TrackOut {
    origin: ConnId,
    origin_mid: Mid,
    user: String,
    source: String,
    kind: MediaKind,
    state: OutState,
    /// Layer the viewer asked for (by tile size).
    want: Rid,
    /// Highest layer the viewer's bandwidth allows right now.
    cap: Rid,
    /// Layer currently forwarded.
    cur: Option<Option<Rid>>,
    /// Timestamp continuity across layer switches.
    ts_offset: i128,
    last_out: Option<(u64, Instant)>,
    need_keyframe: bool,
}

impl TrackOut {
    fn mid(&self) -> Option<Mid> {
        match self.state {
            OutState::ToOpen => None,
            OutState::Negotiating(m) | OutState::Open(m) | OutState::ToStop(m) | OutState::NegotiatingStop(m) => Some(m),
        }
    }
    fn live(&self) -> bool {
        matches!(self.state, OutState::ToOpen | OutState::Negotiating(_) | OutState::Open(_))
    }
}

struct Client {
    id: ConnId,
    room: Arc<str>,
    user: String,
    rtc: Rtc,
    out: UnboundedSender<Out>,
    pending: Option<SdpPendingOffer>,
    sources: HashMap<String, String>,
    tracks_in: Vec<TrackIn>,
    tracks_out: Vec<TrackOut>,
    timeout: Instant,
    joined: Instant,
    connected: bool,
    server_muted: bool,
    /// Allowed to send video (token claim); otherwise video is not forwarded.
    video: bool,
}

/// Things one client's output causes for the others in its room.
enum Prop {
    TrackActive(ConnId, Mid),
    TrackInactive(ConnId, Mid),
    Media(ConnId, MediaData),
    /// Ask `origin` for a keyframe on its incoming `mid`/`rid`.
    Keyframe { origin: ConnId, mid: Mid, rid: Option<Rid>, kind: KeyframeRequestKind },
}

/// Where packets go out: the UDP socket and any open ICE-TCP connections.
pub struct Net {
    udp: Option<(UdpSocket, SocketAddr)>,
    /// Advertised TCP address, and writers for each connected TCP peer.
    tcp: Option<SocketAddr>,
    tcp_peers: HashMap<SocketAddr, UnboundedSender<Vec<u8>>>,
}

impl Net {
    fn send(&self, proto: Protocol, to: SocketAddr, data: &[u8]) {
        match proto {
            Protocol::Udp => {
                if let Some((s, _)) = &self.udp {
                    let _ = s.try_send_to(data, to);
                }
            }
            _ => {
                if let Some(tx) = self.tcp_peers.get(&to) {
                    let _ = tx.send(data.to_vec());
                }
            }
        }
    }
}

async fn recv_udp(udp: &Option<(UdpSocket, SocketAddr)>, buf: &mut [u8]) -> std::io::Result<(usize, SocketAddr)> {
    match udp {
        Some((s, _)) => s.recv_from(buf).await,
        None => std::future::pending().await,
    }
}

pub struct Engine {
    net: Net,
    clients: HashMap<ConnId, Client>,
    rooms: HashMap<Arc<str>, Vec<ConnId>>,
    props: Vec<Prop>,
    buf: Vec<u8>,
}

impl Engine {
    /// `udp`: socket and the address advertised for it. `tcp`: advertised ICE-TCP address.
    pub fn new(udp: Option<(UdpSocket, SocketAddr)>, tcp: Option<SocketAddr>) -> Self {
        let net = Net { udp, tcp, tcp_peers: HashMap::new() };
        Engine { net, clients: HashMap::new(), rooms: HashMap::new(), props: vec![], buf: vec![0; 2000] }
    }

    pub async fn run(mut self, mut rx: UnboundedReceiver<Cmd>, mut tcp_rx: UnboundedReceiver<TcpEvent>) {
        loop {
            let deadline = self
                .clients
                .values()
                .map(|c| c.timeout)
                .min()
                .unwrap_or_else(|| Instant::now() + Duration::from_millis(500))
                .min(Instant::now() + Duration::from_millis(500));
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    Some(cmd) => self.command(cmd),
                    None => return,
                },
                r = recv_udp(&self.net.udp, &mut self.buf) => match r {
                    Ok((n, source)) => {
                        let dest = self.net.udp.as_ref().map(|u| u.1).unwrap();
                        let buf = std::mem::take(&mut self.buf);
                        self.receive(Protocol::Udp, &buf[..n], source, dest);
                        self.buf = buf;
                    }
                    Err(e) => tracing::debug!("udp recv: {e}"),
                },
                Some(ev) = tcp_rx.recv() => match ev {
                    TcpEvent::Open { peer, tx } => { self.net.tcp_peers.insert(peer, tx); }
                    TcpEvent::Closed { peer } => { self.net.tcp_peers.remove(&peer); }
                    TcpEvent::Data { peer, data } => {
                        if let Some(dest) = self.net.tcp {
                            self.receive(Protocol::Tcp, &data, peer, dest);
                        }
                    }
                },
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {}
            }
            let now = Instant::now();
            let due: Vec<ConnId> = self.clients.values().filter(|c| c.timeout <= now).map(|c| c.id).collect();
            for id in due {
                if let Some(c) = self.clients.get_mut(&id) {
                    if let Err(e) = c.rtc.handle_input(Input::Timeout(now)) {
                        tracing::info!(conn = id, "rtc error: {e}");
                        c.rtc.disconnect();
                    }
                    if !c.connected && c.joined.elapsed() > Duration::from_secs(30) {
                        tracing::info!(conn = id, "never connected, dropping");
                        c.rtc.disconnect();
                    }
                }
                self.drive(id);
            }
            self.reap();
        }
    }

    fn receive(&mut self, proto: Protocol, data: &[u8], source: SocketAddr, destination: SocketAddr) {
        let Ok(contents) = data.try_into() else { return };
        let input = Input::Receive(Instant::now(), Receive { proto, source, destination, contents });
        let Some(id) = self.clients.values().find(|c| c.rtc.accepts(&input)).map(|c| c.id) else {
            return;
        };
        let c = self.clients.get_mut(&id).unwrap();
        if let Err(e) = c.rtc.handle_input(input) {
            tracing::info!(conn = id, "rtc input error: {e}");
            c.rtc.disconnect();
        }
        self.drive(id);
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Join { conn, room, user, offer, sources, video, out } => self.join(conn, room, user, offer, sources, video, out),
            Cmd::Answer { conn, answer } => {
                if let Some(c) = self.clients.get_mut(&conn) {
                    c.accept_answer(answer);
                }
                self.drive(conn);
            }
            Cmd::Leave { conn } => self.remove(conn, None),
            Cmd::Layer { conn, user, source, layer } => {
                if let Some(c) = self.clients.get_mut(&conn) {
                    if LAYERS.contains(&layer.as_str()) {
                        for t in c.tracks_out.iter_mut().filter(|t| t.user == user && t.source == source) {
                            t.want = layer.as_str().into();
                        }
                    }
                }
            }
            Cmd::Kick { user, room } => {
                let ids: Vec<ConnId> = self
                    .clients
                    .values()
                    .filter(|c| c.user == user && room.as_deref().is_none_or(|r| &*c.room == r))
                    .map(|c| c.id)
                    .collect();
                for id in ids {
                    self.remove(id, Some("kicked"));
                }
            }
            Cmd::ServerMute { user, muted } => {
                for c in self.clients.values_mut().filter(|c| c.user == user) {
                    c.server_muted = muted;
                }
            }
            Cmd::Stats { reply } => {
                let rooms: serde_json::Map<String, serde_json::Value> = self
                    .rooms
                    .iter()
                    .map(|(r, ids)| {
                        let users: Vec<_> = ids
                            .iter()
                            .filter_map(|i| self.clients.get(i))
                            .map(|c| serde_json::json!({"user_id": c.user, "connected": c.connected, "tracks_in": c.tracks_in.len(), "tracks_out": c.tracks_out.len()}))
                            .collect();
                        (r.to_string(), serde_json::Value::Array(users))
                    })
                    .collect();
                let _ = reply.send(serde_json::json!({ "clients": self.clients.len(), "rooms": rooms }));
            }
        }
    }

    fn join(
        &mut self,
        conn: ConnId,
        room: String,
        user: String,
        offer: SdpOffer,
        sources: HashMap<String, String>,
        video: bool,
        out: UnboundedSender<Out>,
    ) {
        // A user is in at most one call at a time; a new connection replaces the old one.
        let old: Vec<ConnId> = self.clients.values().filter(|c| c.user == user).map(|c| c.id).collect();
        for id in old {
            self.remove(id, Some("replaced"));
        }

        let now = Instant::now();
        let mut rtc = Rtc::builder()
            .set_ice_lite(true)
            .enable_bwe(Some(Bitrate::kbps(1500)))
            .build(now);
        if let Some((_, addr)) = &self.net.udp {
            if let Ok(cand) = Candidate::host(*addr, "udp") {
                rtc.add_local_candidate(cand);
            }
        }
        if let Some(addr) = self.net.tcp {
            if let Ok(cand) = Candidate::builder().tcp().host(addr).tcptype(TcpType::Passive).build() {
                rtc.add_local_candidate(cand);
            }
        }
        let answer = match rtc.sdp_api().accept_offer(offer) {
            Ok(a) => a,
            Err(e) => {
                tracing::info!(conn, "bad offer: {e}");
                let _ = out.send(Out::Close { reason: "bad_offer".into() });
                return;
            }
        };
        let _ = out.send(Out::Answer { sdp: answer.to_sdp_string() });

        let room: Arc<str> = self.rooms.keys().find(|r| ***r == *room).cloned().unwrap_or_else(|| room.into());
        let mut client = Client {
            id: conn,
            room: room.clone(),
            user,
            rtc,
            out,
            pending: None,
            sources,
            tracks_in: vec![],
            tracks_out: vec![],
            timeout: now,
            joined: now,
            connected: false,
            server_muted: false,
            video,
        };
        // Everything already being sent in this room.
        for other in self.rooms.get(&room).into_iter().flatten().filter_map(|i| self.clients.get(i)) {
            for t in other.tracks_in.iter().filter(|t| t.active) {
                client.tracks_out.push(TrackOut::new(other, t));
            }
        }
        tracing::info!(conn, room = &*room, user = client.user, "joined");
        self.clients.insert(conn, client);
        self.rooms.entry(room).or_default().push(conn);
        self.drive(conn);
    }

    fn remove(&mut self, conn: ConnId, reason: Option<&str>) {
        let Some(mut c) = self.clients.remove(&conn) else { return };
        c.rtc.disconnect();
        if let Some(reason) = reason {
            let _ = c.out.send(Out::Close { reason: reason.into() });
        }
        tracing::info!(conn, user = c.user, "left");
        if let Some(ids) = self.rooms.get_mut(&c.room) {
            ids.retain(|i| *i != conn);
            if ids.is_empty() {
                self.rooms.remove(&c.room);
            }
        }
        let peers: Vec<ConnId> = self.rooms.get(&c.room).cloned().unwrap_or_default();
        for p in peers {
            if let Some(o) = self.clients.get_mut(&p) {
                o.stop_from(conn, None);
            }
            self.drive(p);
        }
    }

    fn reap(&mut self) {
        let dead: Vec<ConnId> = self.clients.values().filter(|c| !c.rtc.is_alive()).map(|c| c.id).collect();
        for id in dead {
            self.remove(id, Some("disconnected"));
        }
    }

    /// Poll one client until it has nothing more to say, then fan out what it produced.
    fn drive(&mut self, first: ConnId) {
        let mut queue = vec![first];
        while let Some(id) = queue.pop() {
            let Some(c) = self.clients.get_mut(&id) else { continue };
            c.negotiate();
            c.poll(&self.net, &mut self.props);
            if self.props.is_empty() {
                continue;
            }
            let room = c.room.clone();
            let peers: Vec<ConnId> = self.rooms.get(&room).cloned().unwrap_or_default();
            for p in std::mem::take(&mut self.props) {
                let origin = match &p {
                    Prop::TrackActive(o, _) | Prop::TrackInactive(o, _) | Prop::Media(o, _) => *o,
                    Prop::Keyframe { origin, .. } => {
                        if let Some(o) = self.clients.get_mut(origin) {
                            o.request_keyframe(&p);
                            if !queue.contains(origin) {
                                queue.push(*origin);
                            }
                        }
                        continue;
                    }
                };
                // Split borrow: take the origin's view of the track first.
                let info = self.clients.get(&origin).and_then(|o| match &p {
                    Prop::TrackActive(_, mid) => o.tracks_in.iter().find(|t| t.mid == *mid).map(|t| (o.user.clone(), t.source.clone(), t.kind)),
                    _ => None,
                });
                let muted = self.clients.get(&origin).is_some_and(|o| o.server_muted);
                let seen = match &p {
                    Prop::Media(_, data) => self.clients_seen(origin, data.mid),
                    _ => vec![],
                };
                for &peer in peers.iter().filter(|p| **p != origin) {
                    let Some(v) = self.clients.get_mut(&peer) else { continue };
                    match &p {
                        Prop::TrackActive(_, mid) => {
                            if let Some((user, source, kind)) = &info {
                                if !v.tracks_out.iter().any(|t| t.origin == origin && t.origin_mid == *mid && t.live()) {
                                    v.tracks_out.push(TrackOut {
                                        origin,
                                        origin_mid: *mid,
                                        user: user.clone(),
                                        source: source.clone(),
                                        kind: *kind,
                                        state: OutState::ToOpen,
                                        want: default_layer(source),
                                        cap: "h".into(),
                                        cur: None,
                                        ts_offset: 0,
                                        last_out: None,
                                        need_keyframe: true,
                                    });
                                }
                            }
                        }
                        Prop::TrackInactive(_, mid) => v.stop_from(origin, Some(*mid)),
                        Prop::Media(_, data) => {
                            if muted && data.params.spec().codec.is_audio() {
                                continue;
                            }
                            if let Some(kf) = v.forward(origin, data, &seen) {
                                self.props.push(kf);
                            }
                        }
                        Prop::Keyframe { .. } => unreachable!(),
                    }
                    if !queue.contains(&peer) {
                        queue.push(peer);
                    }
                }
                // Keyframe requests raised while forwarding go to the origin.
                for kf in std::mem::take(&mut self.props) {
                    if let Some(o) = self.clients.get_mut(&origin) {
                        o.request_keyframe(&kf);
                    }
                    if !queue.contains(&origin) {
                        queue.push(origin);
                    }
                }
            }
        }
    }

    /// Which simulcast layers of a track have had media in the last second.
    fn clients_seen(&self, origin: ConnId, mid: Mid) -> Vec<Option<Rid>> {
        let Some(t) = self.clients.get(&origin).and_then(|o| o.tracks_in.iter().find(|t| t.mid == mid)) else {
            return vec![];
        };
        t.seen.iter().filter(|(_, at)| at.elapsed() < Duration::from_millis(1000)).map(|(r, _)| *r).collect()
    }
}

fn default_layer(source: &str) -> Rid {
    // Screen shares are watched large; cameras start at the middle layer and
    // the client asks for "h" when a tile is focused.
    if source == "screen" { "h".into() } else { "m".into() }
}

impl TrackOut {
    fn new(origin: &Client, t: &TrackIn) -> TrackOut {
        TrackOut {
            origin: origin.id,
            origin_mid: t.mid,
            user: origin.user.clone(),
            source: t.source.clone(),
            kind: t.kind,
            state: OutState::ToOpen,
            want: default_layer(&t.source),
            cap: "h".into(),
            cur: None,
            ts_offset: 0,
            last_out: None,
            need_keyframe: true,
        }
    }
}

impl Client {
    fn send(&self, m: Out) {
        let _ = self.out.send(m);
    }

    fn track_list(&self) -> Vec<TrackInfo> {
        self.tracks_out
            .iter()
            .filter(|t| matches!(t.state, OutState::Negotiating(_) | OutState::Open(_)))
            .filter_map(|t| {
                Some(TrackInfo {
                    mid: t.mid()?.to_string(),
                    user_id: t.user.clone(),
                    source: t.source.clone(),
                    kind: if t.kind == MediaKind::Audio { "audio" } else { "video" },
                })
            })
            .collect()
    }

    fn negotiate(&mut self) {
        if self.pending.is_some() || !self.rtc.is_alive() {
            return;
        }
        for t in &mut self.tracks_out {
            if let OutState::Open(m) = t.state {
                if !t.live() {
                    t.state = OutState::ToStop(m);
                }
            }
        }
        let mut change = self.rtc.sdp_api();
        for t in &mut self.tracks_out {
            match t.state {
                OutState::ToOpen => {
                    let mid = change.add_media(t.kind, Direction::SendOnly, Some(t.user.clone()), Some(t.source.clone()), None);
                    t.state = OutState::Negotiating(mid);
                }
                OutState::ToStop(mid) => {
                    change.stop_media(mid);
                    t.state = OutState::NegotiatingStop(mid);
                }
                _ => {}
            }
        }
        if !change.has_changes() {
            return;
        }
        let Some((offer, pending)) = change.apply() else { return };
        self.pending = Some(pending);
        let tracks = self.track_list();
        self.send(Out::Offer { sdp: offer.to_sdp_string(), tracks });
    }

    fn accept_answer(&mut self, answer: SdpAnswer) {
        let Some(pending) = self.pending.take() else { return };
        if let Err(e) = self.rtc.sdp_api().accept_answer(pending, answer) {
            tracing::info!(conn = self.id, "bad answer: {e}");
            self.rtc.disconnect();
            return;
        }
        for t in &mut self.tracks_out {
            if let OutState::Negotiating(m) = t.state {
                t.state = OutState::Open(m);
            }
        }
        self.tracks_out.retain(|t| !matches!(t.state, OutState::NegotiatingStop(_)));
    }

    /// Stop forwarding tracks that come from `origin` (all of them, or one mid).
    fn stop_from(&mut self, origin: ConnId, mid: Option<Mid>) {
        self.tracks_out.retain_mut(|t| {
            if t.origin != origin || mid.is_some_and(|m| m != t.origin_mid) {
                return true;
            }
            match t.state {
                OutState::ToOpen => false,
                OutState::Open(m) | OutState::Negotiating(m) => {
                    t.state = OutState::ToStop(m);
                    true
                }
                _ => true,
            }
        });
    }

    fn poll(&mut self, net: &Net, props: &mut Vec<Prop>) {
        loop {
            if !self.rtc.is_alive() {
                self.timeout = Instant::now();
                return;
            }
            match self.rtc.poll_output() {
                Ok(Output::Transmit(t)) => {
                    net.send(t.proto, t.destination, &t.contents);
                }
                Ok(Output::Timeout(t)) => {
                    self.timeout = t;
                    return;
                }
                Ok(Output::Event(e)) => self.event(e, props),
                Err(e) => {
                    tracing::info!(conn = self.id, "poll error: {e}");
                    self.rtc.disconnect();
                }
            }
        }
    }

    fn event(&mut self, e: Event, props: &mut Vec<Prop>) {
        match e {
            Event::Connected => {
                self.connected = true;
                tracing::info!(conn = self.id, "rtc connected");
            }
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                // Before the first connection this only means "no usable pair yet":
                // an ICE-TCP connection may still be on its way (the never-connected
                // timer covers real failures). After it, the client reconnects afresh.
                if self.connected {
                    self.rtc.disconnect();
                }
            }
            Event::MediaAdded(m) => {
                if !matches!(m.direction, Direction::RecvOnly | Direction::SendRecv) {
                    return;
                }
                let source = self.sources.get(&m.mid.to_string()).cloned().unwrap_or_else(|| {
                    if m.kind == MediaKind::Audio { "mic".into() } else { "camera".into() }
                });
                if !self.video && (m.kind == MediaKind::Video || source == "screen_audio") {
                    return;
                }
                // The microphone is announced at once so peers have the m-line ready;
                // video and screen audio only once they actually flow.
                let active = m.kind == MediaKind::Audio && source != "screen_audio";
                self.tracks_in.push(TrackIn {
                    mid: m.mid,
                    kind: m.kind,
                    source,
                    active,
                    seen: HashMap::new(),
                    last_kf_req: HashMap::new(),
                });
                if active {
                    props.push(Prop::TrackActive(self.id, m.mid));
                }
            }
            Event::MediaData(data) => {
                let Some(t) = self.tracks_in.iter_mut().find(|t| t.mid == data.mid) else { return };
                t.seen.insert(data.rid, Instant::now());
                if !t.active {
                    t.active = true;
                    props.push(Prop::TrackActive(self.id, data.mid));
                }
                if !data.contiguous && t.kind == MediaKind::Video {
                    props.push(Prop::Keyframe { origin: self.id, mid: data.mid, rid: data.rid, kind: KeyframeRequestKind::Pli });
                }
                props.push(Prop::Media(self.id, data));
            }
            Event::StreamPaused(p) => {
                let Some(t) = self.tracks_in.iter_mut().find(|t| t.mid == p.mid) else { return };
                if p.paused {
                    t.seen.remove(&p.rid);
                    if (t.kind == MediaKind::Video || t.source == "screen_audio") && t.active && t.seen.is_empty() {
                        t.active = false;
                        props.push(Prop::TrackInactive(self.id, p.mid));
                    }
                }
            }
            Event::KeyframeRequest(req) => {
                // A viewer's decoder wants a keyframe: pass it to the sender.
                if let Some(t) = self.tracks_out.iter().find(|t| t.mid() == Some(req.mid)) {
                    let rid = t.cur.flatten();
                    props.push(Prop::Keyframe { origin: t.origin, mid: t.origin_mid, rid, kind: req.kind });
                }
            }
            Event::EgressBitrateEstimate(str0m::bwe::BweKind::Twcc { estimate, .. }) => {
                self.adapt_layers(estimate.as_f64());
            }
            _ => {}
        }
    }

    /// Choose simulcast layers to fit the estimated bandwidth to this viewer.
    /// Starts from what the viewer asked for every time, so quality comes back
    /// as soon as the estimate does.
    fn adapt_layers(&mut self, bps: f64) {
        // Rough per-layer costs; screen layers are larger.
        fn cost(source: &str, layer: &str) -> f64 {
            let base = match layer { "h" => 2_500_000.0, "m" => 600_000.0, _ => 150_000.0 };
            if source == "screen" { base * 1.6 } else { base }
        }
        let videos: Vec<usize> = (0..self.tracks_out.len()).filter(|i| self.tracks_out[*i].kind == MediaKind::Video).collect();
        if videos.is_empty() {
            return;
        }
        let budget = bps * 0.85 - 64_000.0 * 4.0;
        let mut layer: HashMap<usize, &'static str> =
            videos.iter().map(|i| (*i, LAYERS.iter().copied().find(|l| *l == &*self.tracks_out[*i].want).unwrap_or("m"))).collect();
        let mut total: f64 = videos.iter().map(|i| cost(&self.tracks_out[*i].source, layer[i])).sum();
        // Step layers down, cameras before screens, until the total fits.
        let mut order = videos.clone();
        order.sort_by_key(|i| self.tracks_out[*i].source == "screen");
        let mut changed = true;
        while total > budget && changed {
            changed = false;
            for i in &order {
                let cur = layer[i];
                let next = match cur { "h" => "m", "m" => "l", _ => continue };
                let src = &self.tracks_out[*i].source;
                total -= cost(src, cur) - cost(src, next);
                layer.insert(*i, next);
                changed = true;
                if total <= budget {
                    break;
                }
            }
        }
        for (i, l) in layer {
            self.tracks_out[i].cap = l.into();
        }
    }

    /// Write one frame from `origin` to this viewer, choosing the simulcast layer.
    /// Returns a keyframe request when a layer switch is waiting for one.
    fn forward(&mut self, origin: ConnId, data: &MediaData, seen: &[Option<Rid>]) -> Option<Prop> {
        let t = self.tracks_out.iter_mut().find(|t| t.origin == origin && t.origin_mid == data.mid)?;
        let OutState::Open(mid) = t.state else { return None };

        let mut kf = None;
        if data.rid.is_some() {
            // Best layer at or below what is wanted that is actually arriving.
            let pos = |r: &Rid| LAYERS.iter().position(|l| *l == &**r).unwrap_or(1);
            let wanted = pos(&t.want).max(pos(&t.cap));
            let target = LAYERS[wanted..]
                .iter()
                .map(|l| Some(Rid::from(*l)))
                .find(|r| seen.contains(r))
                .or_else(|| LAYERS.iter().rev().map(|l| Some(Rid::from(*l))).find(|r| seen.contains(r)))
                .unwrap_or(data.rid);
            if t.cur != Some(target) {
                if data.rid == target && data.is_keyframe() {
                    t.cur = Some(target);
                    t.need_keyframe = false;
                    // Keep the outgoing RTP clock continuous across the switch.
                    if let Some((last_ts, last_at)) = t.last_out {
                        let freq = data.time.denom() as f64;
                        let gap = data.network_time.saturating_duration_since(last_at).as_secs_f64().max(0.001);
                        let expected = last_ts as i128 + (gap * freq) as i128;
                        t.ts_offset = expected - data.time.numer() as i128;
                    }
                } else if data.rid == target {
                    kf = Some(Prop::Keyframe { origin, mid: data.mid, rid: target, kind: KeyframeRequestKind::Pli });
                }
            }
            if t.cur != Some(data.rid) {
                return kf;
            }
        } else if t.kind == MediaKind::Video && t.need_keyframe {
            if !data.is_keyframe() {
                return Some(Prop::Keyframe { origin, mid: data.mid, rid: None, kind: KeyframeRequestKind::Pli });
            }
            t.need_keyframe = false;
        }

        let ts = (data.time.numer() as i128 + t.ts_offset).max(0) as u64;
        t.last_out = Some((ts, data.network_time));
        let time = MediaTime::new(ts, data.time.frequency());
        let writer = self.rtc.writer(mid)?;
        let pt = writer.match_params(data.params)?;
        if let Err(e) = writer.write(pt, data.network_time, time, data.data.clone()) {
            tracing::debug!(conn = self.id, "write failed: {e}");
        }
        kf
    }

    fn request_keyframe(&mut self, p: &Prop) {
        let Prop::Keyframe { mid, rid, kind, .. } = p else { return };
        let Some(t) = self.tracks_in.iter_mut().find(|t| t.mid == *mid) else { return };
        let now = Instant::now();
        if t.last_kf_req.get(rid).is_some_and(|at| now.duration_since(*at) < Duration::from_millis(500)) {
            return;
        }
        t.last_kf_req.insert(*rid, now);
        if let Some(mut w) = self.rtc.writer(*mid) {
            let _ = w.request_keyframe(*rid, *kind);
        }
    }
}
