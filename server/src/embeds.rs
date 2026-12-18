//! Link previews: fetch pages linked in a message and pull out title/description/image.
use futures::StreamExt;
use scraper::{Html, Selector};
use serde::Serialize;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use url::Url;

use crate::gateway::hub::Target;
use crate::id::Id;
use crate::models;
use crate::state::AppState;

const MAX_LINKS: usize = 3;
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Serialize, Debug, Default, PartialEq)]
pub struct Embed {
    pub url: String,
    #[serde(rename = "type")]
    pub kind: &'static str, // "link" | "image"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// URLs in message text, skipping code and links wrapped in <> (which opt out).
pub fn extract_urls(content: &str) -> Vec<Url> {
    let mut out: Vec<Url> = vec![];
    let mut in_code = false;
    for (i, part) in content.split('`').enumerate() {
        if i > 0 {
            in_code = !in_code;
        }
        if in_code {
            continue;
        }
        for word in part.split_whitespace() {
            if word.starts_with('<') {
                continue;
            }
            let w = word.trim_start_matches(['(', '[', '"']).trim_end_matches(|c: char| ".,!?;:)]'\"|*_~".contains(c));
            if !(w.starts_with("http://") || w.starts_with("https://")) {
                continue;
            }
            if let Ok(u) = Url::parse(w) {
                if !out.contains(&u) {
                    out.push(u);
                }
            }
        }
    }
    out.truncate(MAX_LINKS);
    out
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_broadcast() || v.is_unspecified() || v.is_documentation() || v.octets()[0] == 100 && (v.octets()[1] & 0xc0) == 64 || v.octets()[0] >= 224),
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = v.segments()[0];
            !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80)
        }
    }
}

async fn safe_addr(url: &Url, allow_private: bool) -> Option<SocketAddr> {
    let host = url.host_str()?;
    let port = url.port_or_known_default()?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.ok()?.collect();
    let first = *addrs.first()?;
    if !allow_private && !addrs.iter().all(|a| is_public(a.ip())) {
        return None;
    }
    Some(first)
}

/// GET with SSRF protection: every hop's address is checked and pinned.
async fn fetch(st: &AppState, mut url: Url) -> Option<(Url, String, Vec<u8>)> {
    for _ in 0..4 {
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let addr = safe_addr(&url, st.cfg.allow_private_previews).await?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(6))
            .user_agent("Mozilla/5.0 (compatible; MoshLinkPreview/1.0)")
            .resolve(url.host_str()?, addr)
            .build()
            .ok()?;
        let resp = client.get(url.clone()).header("accept", "text/html,image/*;q=0.9,*/*;q=0.5").send().await.ok()?;
        if resp.status().is_redirection() {
            let loc = resp.headers().get("location")?.to_str().ok()?;
            url = url.join(loc).ok()?;
            continue;
        }
        if !resp.status().is_success() {
            return None;
        }
        let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
        if ct.starts_with("image/") {
            return Some((url, ct, vec![]));
        }
        if !ct.contains("html") {
            return None;
        }
        let mut body = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.ok()?;
            body.extend_from_slice(&chunk);
            if body.len() >= MAX_BYTES {
                break;
            }
        }
        return Some((url, ct, body));
    }
    None
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end())
    } else {
        s
    }
}

pub fn parse_html(url: &Url, html: &str) -> Embed {
    let doc = Html::parse_document(html);
    let meta = |names: &[&str]| -> Option<String> {
        for n in names {
            for attr in ["property", "name"] {
                let sel = Selector::parse(&format!("meta[{attr}=\"{n}\"]")).ok()?;
                if let Some(el) = doc.select(&sel).next() {
                    if let Some(c) = el.value().attr("content") {
                        let c = c.trim();
                        if !c.is_empty() {
                            return Some(c.to_string());
                        }
                    }
                }
            }
        }
        None
    };
    let title = meta(&["og:title", "twitter:title"]).or_else(|| {
        let sel = Selector::parse("title").ok()?;
        doc.select(&sel).next().map(|t| t.text().collect::<String>()).filter(|t| !t.trim().is_empty())
    });
    let image = meta(&["og:image", "og:image:url", "twitter:image"])
        .and_then(|i| url.join(&i).ok())
        .filter(|u| u.scheme() == "https" || u.scheme() == "http")
        .map(|u| u.to_string());
    Embed {
        url: url.to_string(),
        kind: "link",
        site_name: meta(&["og:site_name"]).map(|s| clip(&s, 80)).or_else(|| url.host_str().map(|h| h.trim_start_matches("www.").to_string())),
        title: title.map(|t| clip(&t, 200)),
        description: meta(&["og:description", "twitter:description", "description"]).map(|d| clip(&d, 350)),
        image,
    }
}

async fn preview(st: &AppState, url: Url) -> Option<Embed> {
    let (final_url, ct, body) = fetch(st, url.clone()).await?;
    if ct.starts_with("image/") {
        return Some(Embed { url: final_url.to_string(), kind: "image", image: Some(final_url.to_string()), ..Default::default() });
    }
    let html = String::from_utf8_lossy(&body);
    let mut e = parse_html(&final_url, &html);
    e.url = url.to_string();
    if e.title.is_none() && e.description.is_none() {
        return None;
    }
    Some(e)
}

pub fn spawn(st: AppState, message_id: Id, content: String, audience: Target) {
    let urls = extract_urls(&content);
    if urls.is_empty() {
        return;
    }
    tokio::spawn(async move {
        let mut embeds = vec![];
        for u in urls {
            if let Some(e) = preview(&st, u).await {
                embeds.push(e);
            }
        }
        if embeds.is_empty() {
            return;
        }
        let v = serde_json::to_value(&embeds).unwrap_or_default();
        // Only apply if the message wasn't edited away from these links meanwhile.
        let r = sqlx::query("UPDATE messages SET embeds = $1 WHERE id = $2 AND content = $3").bind(&v).bind(message_id).bind(&content).execute(&st.db).await;
        if matches!(r, Ok(ref x) if x.rows_affected() > 0) {
            if let Ok(m) = models::message(&st.db, message_id).await {
                st.hub.dispatch(&audience, "message_update", &m);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        let u = extract_urls("see https://a.com/x, and <https://b.com> `https://c.com` (https://d.com/y)");
        let s: Vec<String> = u.iter().map(|u| u.to_string()).collect();
        assert_eq!(s, vec!["https://a.com/x", "https://d.com/y"]);
    }
    #[test]
    fn html() {
        let url = Url::parse("https://example.com/p").unwrap();
        let e = parse_html(&url, r#"<html><head><title>T</title><meta property="og:description" content="Desc"><meta property="og:image" content="/i.png"></head></html>"#);
        assert_eq!(e.title.as_deref(), Some("T"));
        assert_eq!(e.description.as_deref(), Some("Desc"));
        assert_eq!(e.image.as_deref(), Some("https://example.com/i.png"));
    }
    #[test]
    fn private_ips() {
        assert!(!is_public("127.0.0.1".parse().unwrap()));
        assert!(!is_public("10.1.2.3".parse().unwrap()));
        assert!(!is_public("169.254.169.254".parse().unwrap()));
        assert!(!is_public("::1".parse().unwrap()));
        assert!(is_public("1.1.1.1".parse().unwrap()));
    }
}
