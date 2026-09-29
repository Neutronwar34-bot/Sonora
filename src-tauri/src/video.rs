//! Video mode (docs/specs/ui-shell-and-views.md, "Modo video"): the page's
//! `<video>` asks `sonora://localhost/video/<id>?h=<px>` and this proxy
//! answers with byte ranges of the video-only stream, fetched with the
//! headers the stream was resolved with. The audio keeps playing from the
//! engine; the video is muted and follows its position.

use std::sync::Arc;

use sonora_resolver::Resolver;
use tauri::http::{HeaderValue, Request, Response, StatusCode, header};

/// Largest slice answered per request; the WebView asks for the rest.
const CHUNK: u64 = 2 * 1024 * 1024;
const DEFAULT_HEIGHT: u32 = 720;

/// A YouTube video id: 11 characters of the base64url alphabet.
pub fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Byte range asked by a `Range` header, capped at [`CHUNK`] bytes and at
/// the end of the file when its size is known.
pub fn requested_range(range: Option<&str>, total: Option<u64>) -> Option<(u64, u64)> {
    let (start, end) = match range.and_then(|r| r.trim().strip_prefix("bytes=")) {
        None => (0, None),
        Some(spec) => {
            let (a, b) = spec.split_once('-')?;
            let start: u64 = a.trim().parse().ok()?;
            let end = b.trim();
            (
                start,
                if end.is_empty() {
                    None
                } else {
                    Some(end.parse::<u64>().ok()?)
                },
            )
        }
    };
    let mut last = end.unwrap_or(u64::MAX).min(start + CHUNK - 1);
    if let Some(total) = total {
        if start >= total {
            return None;
        }
        last = last.min(total - 1);
    }
    (last >= start).then_some((start, last))
}

fn plain(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(status.as_str().as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn height_param(query: Option<&str>) -> u32 {
    query
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("h=")))
        .and_then(|h| h.parse().ok())
        .filter(|h| (144..=2160).contains(h))
        .unwrap_or(DEFAULT_HEIGHT)
}

/// Answers one `sonora://localhost/video/<id>` request.
pub async fn handle(
    resolver: Option<Arc<Resolver>>,
    id: &str,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let Some(resolver) = resolver else {
        return plain(StatusCode::SERVICE_UNAVAILABLE);
    };
    if !valid_video_id(id) {
        return plain(StatusCode::BAD_REQUEST);
    }
    let height = height_param(request.uri().query());
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let Ok(http) = sonora_common::http::shared() else {
        return plain(StatusCode::SERVICE_UNAVAILABLE);
    };
    for attempt in 0..2 {
        let stream = match resolver.resolve_video(id, height).await {
            Ok(s) => s,
            Err(e) => {
                tracing::debug!(id, "video not available: {e}");
                return plain(StatusCode::NOT_FOUND);
            }
        };
        let Some((start, end)) = requested_range(range.as_deref(), stream.content_length) else {
            return plain(StatusCode::RANGE_NOT_SATISFIABLE);
        };
        let mut req = http
            .get(&stream.url)
            .header(header::RANGE, format!("bytes={start}-{end}"));
        for (k, v) in &stream.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(id, "video request failed: {e}");
                return plain(StatusCode::BAD_GATEWAY);
            }
        };
        let status = res.status();
        if (status == StatusCode::FORBIDDEN || status == StatusCode::GONE) && attempt == 0 {
            // Expired or refused URL: resolve again once.
            resolver.invalidate_video(id);
            continue;
        }
        if !status.is_success() {
            return plain(StatusCode::BAD_GATEWAY);
        }
        let upstream_range = res.headers().get(header::CONTENT_RANGE).cloned();
        let body = match res.bytes().await {
            Ok(b) => b.to_vec(),
            Err(_) => return plain(StatusCode::BAD_GATEWAY),
        };
        let content_range = upstream_range.unwrap_or_else(|| {
            let total = stream
                .content_length
                .map_or_else(|| "*".to_owned(), |t| t.to_string());
            let last = start + (body.len() as u64).saturating_sub(1);
            HeaderValue::from_str(&format!("bytes {start}-{last}/{total}"))
                .unwrap_or(HeaderValue::from_static("bytes */*"))
        });
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, stream.mime.as_str())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_RANGE, content_range)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, "no-store")
            .body(body)
            .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR));
    }
    plain(StatusCode::BAD_GATEWAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_capped_to_a_chunk_and_the_file() {
        assert_eq!(requested_range(None, Some(10)), Some((0, 9)));
        assert_eq!(
            requested_range(Some("bytes=0-"), None),
            Some((0, CHUNK - 1))
        );
        assert_eq!(
            requested_range(Some("bytes=100-"), Some(CHUNK * 10)),
            Some((100, 100 + CHUNK - 1))
        );
        assert_eq!(requested_range(Some("bytes=5-9"), Some(100)), Some((5, 9)));
        assert_eq!(
            requested_range(Some("bytes=90-"), Some(100)),
            Some((90, 99))
        );
        assert_eq!(requested_range(Some("bytes=100-"), Some(100)), None);
        assert_eq!(requested_range(Some("bytes=abc"), None), None);
        assert_eq!(requested_range(Some("bytes=9-5"), None), None);
    }

    #[test]
    fn video_ids_and_heights_are_checked() {
        assert!(valid_video_id("dQw4w9WgXcQ"));
        assert!(!valid_video_id("../../etc/p"));
        assert!(!valid_video_id("short"));
        assert_eq!(height_param(Some("h=480")), 480);
        assert_eq!(height_param(Some("h=99999")), DEFAULT_HEIGHT);
        assert_eq!(height_param(None), DEFAULT_HEIGHT);
    }
}
