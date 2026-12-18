//! 64-bit snowflake ids. Serialized as strings so JavaScript keeps full precision.
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 2025-01-01T00:00:00Z in ms.
pub const EPOCH_MS: u64 = 1_735_689_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, sqlx::Type)]
#[sqlx(transparent)]
pub struct Id(pub i64);

impl Id {
    pub fn created_at(self) -> chrono::DateTime<chrono::Utc> {
        let ms = ((self.0 as u64) >> 22) + EPOCH_MS;
        chrono::DateTime::from_timestamp_millis(ms as i64).unwrap_or_default()
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for Id {
    type Err = std::num::ParseIntError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse().map(Id)
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            S(String),
            N(i64),
        }
        match Raw::deserialize(d)? {
            Raw::S(s) => s.parse().map(Id).map_err(de::Error::custom),
            Raw::N(n) => Ok(Id(n)),
        }
    }
}

struct State {
    last_ms: u64,
    seq: u64,
}

static GEN: Mutex<State> = Mutex::new(State { last_ms: 0, seq: 0 });
static WORKER: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

pub fn set_worker(w: u64) {
    let _ = WORKER.set(w & 0x3ff);
}

pub fn next() -> Id {
    let worker = *WORKER.get().unwrap_or(&0);
    let mut st = GEN.lock().unwrap();
    let mut now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64 - EPOCH_MS;
    if now < st.last_ms {
        now = st.last_ms; // clock went backwards: stay monotonic
    }
    if now == st.last_ms {
        st.seq = (st.seq + 1) & 0xfff;
        if st.seq == 0 {
            now += 1; // sequence exhausted in this ms: borrow the next one
        }
    } else {
        st.seq = 0;
    }
    st.last_ms = now;
    Id(((now << 22) | (worker << 12) | st.seq) as i64)
}

/// Smallest id that could have been made at `t` — used for time-based queries.
pub fn from_time(t: chrono::DateTime<chrono::Utc>) -> Id {
    let ms = (t.timestamp_millis() as u64).saturating_sub(EPOCH_MS);
    Id((ms << 22) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monotonic_and_unique() {
        let mut prev = next();
        for _ in 0..10_000 {
            let n = next();
            assert!(n > prev);
            prev = n;
        }
    }
    #[test]
    fn serde_string() {
        let id = Id(1234567890123456789);
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"1234567890123456789\"");
        let back: Id = serde_json::from_str("\"1234567890123456789\"").unwrap();
        assert_eq!(back, id);
    }
}
