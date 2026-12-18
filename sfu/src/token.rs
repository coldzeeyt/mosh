//! Voice tokens issued by the API. Format: `base64url(json).base64url(hmac_sha256(secret, json_b64))`.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;

#[derive(Debug, Clone, Deserialize)]
pub struct Claims {
    /// User id.
    pub u: String,
    /// Room (voice or DM channel id).
    pub r: String,
    /// Expiry, unix seconds.
    pub e: i64,
    /// May send video (camera / screen share).
    #[serde(default)]
    pub v: bool,
}

pub fn verify(secret: &[u8], token: &str) -> Option<Claims> {
    let (body, sig) = token.split_once('.')?;
    let sig = B64.decode(sig).ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).ok()?;
    mac.update(body.as_bytes());
    mac.verify_slice(&sig).ok()?;
    let claims: Claims = serde_json::from_slice(&B64.decode(body).ok()?).ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    (claims.e > now).then_some(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &[u8], json: &str) -> String {
        let body = B64.encode(json);
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(body.as_bytes());
        format!("{body}.{}", B64.encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn accepts_valid_rejects_tampered_and_expired() {
        let t = sign(b"k", r#"{"u":"1","r":"2","e":99999999999}"#);
        assert_eq!(verify(b"k", &t).unwrap().r, "2");
        assert!(verify(b"other", &t).is_none());
        let tampered = format!("{}x", t);
        assert!(verify(b"k", &tampered).is_none());
        let old = sign(b"k", r#"{"u":"1","r":"2","e":10}"#);
        assert!(verify(b"k", &old).is_none());
    }
}
