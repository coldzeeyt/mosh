use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use object_store::{path::Path as StorePath, ObjectStore, PutPayload};

use crate::auth::Auth;
use crate::error::{bad, ApiError, ApiResult};
use crate::id;
use crate::models::Attachment;
use crate::state::AppState;

pub struct Upload {
    pub filename: String,
    pub content_type: String,
    pub data: Bytes,
}

/// Read the first file field of a multipart body.
pub async fn read_file(mut mp: Multipart, max: usize) -> ApiResult<Upload> {
    while let Some(field) = mp.next_field().await.map_err(|e| bad(e.to_string()))? {
        if field.file_name().is_none() {
            continue;
        }
        let filename = sanitize(field.file_name().unwrap_or("file"));
        let mut ct = field.content_type().unwrap_or("application/octet-stream").to_string();
        let data = field.bytes().await.map_err(|_| ApiError::TooLarge)?;
        if data.len() > max {
            return Err(ApiError::TooLarge);
        }
        if data.is_empty() {
            return Err(bad("That file is empty"));
        }
        if ct == "application/octet-stream" {
            ct = mime_guess::from_path(&filename).first_or_octet_stream().to_string();
        }
        return Ok(Upload { filename, content_type: ct, data });
    }
    Err(bad("No file was sent"))
}

pub fn sanitize(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let s: String = base
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .take(100)
        .collect();
    if s.trim_matches('.').is_empty() { "file".into() } else { s }
}

pub fn is_image(ct: &str) -> bool {
    matches!(ct, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
}

pub async fn put(st: &AppState, key: &str, data: Bytes) -> ApiResult<()> {
    st.store.put(&StorePath::from(key), PutPayload::from_bytes(data)).await.map_err(anyhow::Error::from)?;
    Ok(())
}

/// Store an image (avatar / icon). Returns the storage key.
pub async fn store_image(st: &AppState, prefix: &str, up: Upload) -> ApiResult<String> {
    if !is_image(&up.content_type) {
        return Err(bad("Pick a PNG, JPEG, GIF or WebP image"));
    }
    if imagesize::blob_size(&up.data).is_err() {
        return Err(bad("That image could not be read"));
    }
    let ext = up.content_type.trim_start_matches("image/");
    let key = format!("{prefix}/{}.{ext}", id::next());
    put(st, &key, up.data).await?;
    Ok(key)
}

pub async fn upload_attachment(State(st): State<AppState>, a: Auth, mp: Multipart) -> ApiResult<Json<Attachment>> {
    st.limiter.check("upload", &a.user_id.to_string(), 10.0, 0.5).map_err(ApiError::RateLimited)?;
    let up = read_file(mp, st.cfg.max_upload_bytes).await?;
    let (w, h) = if is_image(&up.content_type) {
        match imagesize::blob_size(&up.data) {
            Ok(s) => (Some(s.width as i32), Some(s.height as i32)),
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };
    let aid = id::next();
    let key = format!("attachments/{aid}/{}", up.filename);
    let size = up.data.len() as i64;
    put(&st, &key, up.data).await?;
    let att: Attachment = sqlx::query_as(
        "INSERT INTO attachments (id, uploader_id, filename, content_type, size, storage_key, width, height)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         RETURNING id, message_id, filename, content_type, size, storage_key, width, height",
    )
    .bind(aid)
    .bind(a.user_id)
    .bind(&up.filename)
    .bind(&up.content_type)
    .bind(size)
    .bind(&key)
    .bind(w)
    .bind(h)
    .fetch_one(&st.db)
    .await?;
    Ok(Json(Attachment { url: format!("/files/{key}"), ..att }))
}

pub async fn serve(State(st): State<AppState>, Path(key): Path<String>) -> Response {
    if key.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let res = match st.store.get(&StorePath::from(key.as_str())).await {
        Ok(r) => r,
        Err(object_store::Error::NotFound { .. }) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            tracing::error!(?e, "file read");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let ct = mime_guess::from_path(&key).first_or_octet_stream().to_string();
    let inline = is_image(&ct) || ct.starts_with("video/") || ct.starts_with("audio/");
    let len = res.meta.size;
    let stream = res.into_stream();
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(if inline { &ct } else { "application/octet-stream" }).unwrap());
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; img-src 'self'; media-src 'self'; sandbox"));
    if !inline {
        let name = key.rsplit('/').next().unwrap_or("file");
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    resp
}

