//! In-memory registry of live gateway connections, used to fan out events.
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use tokio::sync::mpsc;

use crate::id::Id;

#[derive(Clone, Debug)]
pub enum Target {
    /// Every connected member of a server.
    Server(Id),
    /// Specific users (DM recipients, the user themself, ...).
    Users(Vec<Id>),
}

pub type Frame = axum::extract::ws::Utf8Bytes;

struct Conn {
    user_id: Id,
    servers: HashSet<Id>,
    tx: mpsc::Sender<Frame>,
    afk: bool,
}

#[derive(Default)]
struct Inner {
    conns: HashMap<u64, Conn>,
    by_user: HashMap<Id, HashSet<u64>>,
    /// The status each online user picked (online / idle / dnd / invisible).
    chosen: HashMap<Id, String>,
}

#[derive(Default)]
pub struct Hub {
    inner: RwLock<Inner>,
    next: AtomicU64,
}

pub fn frame<T: Serialize>(op: &str, d: &T) -> Frame {
    let v = serde_json::json!({ "op": op, "d": d });
    Frame::from(v.to_string())
}

impl Hub {
    pub fn register(&self, user_id: Id, servers: HashSet<Id>, status: String, tx: mpsc::Sender<Frame>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut g = self.inner.write().unwrap();
        g.conns.insert(id, Conn { user_id, servers, tx, afk: false });
        g.by_user.entry(user_id).or_default().insert(id);
        g.chosen.insert(user_id, status);
        id
    }

    /// Returns true if that was the user's last connection.
    pub fn unregister(&self, conn: u64) -> bool {
        let mut g = self.inner.write().unwrap();
        let Some(c) = g.conns.remove(&conn) else { return false };
        let last = match g.by_user.get_mut(&c.user_id) {
            Some(set) => {
                set.remove(&conn);
                set.is_empty()
            }
            None => true,
        };
        if last {
            g.by_user.remove(&c.user_id);
            g.chosen.remove(&c.user_id);
        }
        last
    }

    pub fn subscribe(&self, user_id: Id, server_id: Id) {
        let mut g = self.inner.write().unwrap();
        let ids: Vec<u64> = g.by_user.get(&user_id).map(|s| s.iter().copied().collect()).unwrap_or_default();
        for id in ids {
            if let Some(c) = g.conns.get_mut(&id) {
                c.servers.insert(server_id);
            }
        }
    }

    pub fn unsubscribe(&self, user_id: Id, server_id: Id) {
        let mut g = self.inner.write().unwrap();
        let ids: Vec<u64> = g.by_user.get(&user_id).map(|s| s.iter().copied().collect()).unwrap_or_default();
        for id in ids {
            if let Some(c) = g.conns.get_mut(&id) {
                c.servers.remove(&server_id);
            }
        }
    }

    pub fn set_chosen(&self, user_id: Id, status: &str) {
        let mut g = self.inner.write().unwrap();
        if g.chosen.contains_key(&user_id) {
            g.chosen.insert(user_id, status.to_string());
        }
    }

    pub fn set_afk(&self, conn: u64, afk: bool) {
        let mut g = self.inner.write().unwrap();
        if let Some(c) = g.conns.get_mut(&conn) {
            c.afk = afk;
        }
    }

    /// What other people see: online / idle / dnd / offline.
    pub fn presence(&self, user_id: Id) -> &'static str {
        let g = self.inner.read().unwrap();
        let Some(conns) = g.by_user.get(&user_id) else { return "offline" };
        match g.chosen.get(&user_id).map(String::as_str) {
            Some("invisible") => "offline",
            Some("dnd") => "dnd",
            Some("idle") => "idle",
            _ => {
                // Idle only when every open client is idle.
                if conns.iter().all(|c| g.conns.get(c).map(|c| c.afk).unwrap_or(true)) { "idle" } else { "online" }
            }
        }
    }

    pub fn online_users(&self) -> usize {
        self.inner.read().unwrap().by_user.len()
    }

    /// Send to one connection only.
    pub fn send_conn<T: Serialize>(&self, conn: u64, op: &str, d: &T) {
        let g = self.inner.read().unwrap();
        if let Some(c) = g.conns.get(&conn) {
            let _ = c.tx.try_send(frame(op, d));
        }
    }

    pub fn dispatch<T: Serialize>(&self, target: &Target, op: &str, d: &T) {
        self.send(target, frame(op, d), None);
    }

    /// Send to a target, optionally skipping one user (e.g. the typer).
    pub fn send(&self, target: &Target, f: Frame, except: Option<Id>) {
        let g = self.inner.read().unwrap();
        let mut dead = vec![];
        let mut push = |id: u64, c: &Conn| {
            if Some(c.user_id) == except {
                return;
            }
            if c.tx.try_send(f.clone()).is_err() {
                dead.push(id);
            }
        };
        match target {
            Target::Server(sid) => {
                for (id, c) in g.conns.iter() {
                    if c.servers.contains(sid) {
                        push(*id, c);
                    }
                }
            }
            Target::Users(users) => {
                for u in users {
                    if let Some(set) = g.by_user.get(u) {
                        for id in set {
                            if let Some(c) = g.conns.get(id) {
                                push(*id, c);
                            }
                        }
                    }
                }
            }
        }
        drop(g);
        // A client that can't keep up gets disconnected; it will reconnect and resync.
        if !dead.is_empty() {
            let mut g = self.inner.write().unwrap();
            for id in dead {
                if let Some(c) = g.conns.get_mut(&id) {
                    let (tx, _) = mpsc::channel(1);
                    c.tx = tx;
                }
            }
        }
    }
}
