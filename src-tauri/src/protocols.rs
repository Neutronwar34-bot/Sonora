//! `sonora://` protocol: images and artwork derivatives served from the disk
//! cache, so binaries never travel through IPC (see `docs/specs/cache.md`).
//!
//! - `sonora://localhost/img/<base64url(url)>?s=<px>`
//! - `sonora://localhost/art/blur/<base64url(url)>`
//! - `sonora://localhost/art/palette/<base64url(url)>` (JSON)
//!
//! On Windows the WebView reaches it as `http://sonora.localhost/...`.

use std::sync::Arc;

use sonora_cache::ImageCache;
use sonora_cache::images::decode_url;
use tauri::http::{Request, Response, StatusCode, header};

fn respond(status: StatusCode, mime: &str, body: Vec<u8>, cacheable: bool) -> Response<Vec<u8>> {
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if cacheable {
        b = b.header(header::CACHE_CONTROL, "public, max-age=31536000, immutable");
    }
    b.body(body).unwrap_or_else(|_| Response::new(Vec::new()))
}

fn error(status: StatusCode) -> Response<Vec<u8>> {
    respond(
        status,
        "text/plain",
        status.as_str().as_bytes().to_vec(),
        false,
    )
}

fn size_param(query: Option<&str>) -> u32 {
    query
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("s=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

/// Handles one request.
pub async fn handle(
    images: Option<Arc<ImageCache>>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let Some(images) = images else {
        return error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let uri = request.uri();
    let segments: Vec<&str> = uri.path().trim_start_matches('/').split('/').collect();
    let (kind, encoded) = match segments.as_slice() {
        ["img", enc] => ("img", *enc),
        ["art", variant, enc] => (*variant, *enc),
        _ => return error(StatusCode::NOT_FOUND),
    };
    let Ok(url) = decode_url(encoded) else {
        return error(StatusCode::BAD_REQUEST);
    };
    let result = match kind {
        "img" => images.get(&url, size_param(uri.query())).await,
        "blur" => images.blur(&url).await,
        "palette" => images.palette(&url).await,
        _ => return error(StatusCode::NOT_FOUND),
    };
    match result {
        Ok((bytes, mime)) => respond(StatusCode::OK, mime, bytes, true),
        Err(e) => {
            tracing::debug!(url, kind, "image request failed: {e}");
            error(StatusCode::BAD_GATEWAY)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_parameter() {
        assert_eq!(size_param(Some("s=512")), 512);
        assert_eq!(size_param(Some("x=1&s=64")), 64);
        assert_eq!(size_param(None), 256);
    }
}
