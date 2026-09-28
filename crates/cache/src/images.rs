//! Image cache behind the `sonora://img` and `sonora://art` protocols.
//!
//! URLs arrive base64url-encoded in the path (no hash→URL registry needed);
//! files are stored as `<sha256(url)[..20]>_<px>.<ext>`. Sizes are normalized
//! to 64/128/256/512/1024 and requested from the CDN at that size.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub const SIZES: [u32; 5] = [64, 128, 256, 512, 1024];
pub const DEFAULT_LIMIT: u64 = 500 * 1024 * 1024;
/// Trigger an LRU sweep after this many bytes written.
const SWEEP_EVERY: u64 = 50 * 1024 * 1024;

/// Rounds a requested size up to a normalized one.
pub fn normalize_size(px: u32) -> u32 {
    SIZES.iter().copied().find(|s| *s >= px).unwrap_or(1024)
}

pub fn encode_url(url: &str) -> String {
    URL_SAFE_NO_PAD.encode(url)
}

/// Decodes the base64url path segment back to an http(s) URL.
pub fn decode_url(segment: &str) -> Result<String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(segment.trim_end_matches('='))
        .map_err(|_| Error::Invalid("bad image key".into()))?;
    let url = String::from_utf8(bytes).map_err(|_| Error::Invalid("bad image key".into()))?;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(Error::Invalid("only http(s) images".into()));
    }
    Ok(url)
}

fn key(url: &str) -> String {
    Sha256::digest(url.as_bytes())
        .iter()
        .take(10)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Rewrites a thumbnail URL to request `px` pixels from the CDN.
pub fn sized_url(url: &str, px: u32) -> String {
    let googleusercontent = url.contains("googleusercontent.com") || url.contains("ggpht.com");
    if googleusercontent {
        // lh3/yt3: size params live after the last '=' (e.g. "=w120-h120-l90-rj").
        let base = match url.rfind('=') {
            Some(i) if url[i..].contains('w') || url[i..].contains('s') => &url[..i],
            _ => url,
        };
        return format!("{base}=w{px}-h{px}-l90-rj");
    }
    if url.contains("i.ytimg.com/vi") {
        // Video thumbnails come in fixed names; pick the smallest that covers `px`.
        let name = match px {
            0..=180 => "mqdefault",
            181..=360 => "hqdefault",
            361..=640 => "sddefault",
            _ => "maxresdefault",
        };
        if let Some(slash) = url.rfind('/') {
            let ext = url
                .rsplit('.')
                .next()
                .filter(|e| e.len() <= 5)
                .unwrap_or("jpg");
            return format!("{}/{name}.{ext}", &url[..slash]);
        }
    }
    url.to_owned()
}

fn mime_of(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'G', b'I', b'F', ..] => "image/gif",
        _ => "application/octet-stream",
    }
}

fn ext_of(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Swatch {
    pub hex: String,
    /// Share of pixels (0–1).
    pub weight: f32,
}

/// Dominant colors of an artwork, plus an accent adjusted for dark backgrounds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Palette {
    pub colors: Vec<Swatch>,
    pub accent: String,
}

pub struct ImageCache {
    dir: PathBuf,
    http: reqwest::Client,
    limit: AtomicU64,
    written: AtomicU64,
}

impl ImageCache {
    pub fn open(dir: &Path, http: reqwest::Client, limit: u64) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            http,
            limit: AtomicU64::new(limit),
            written: AtomicU64::new(0),
        })
    }

    fn find(&self, stem: &str) -> Option<(PathBuf, &'static str)> {
        for ext in ["jpg", "png", "webp", "gif", "json", "txt"] {
            let p = self.dir.join(format!("{stem}.{ext}"));
            if p.is_file() {
                let mime = match ext {
                    "json" => "application/json",
                    "txt" => "text/plain; charset=utf-8",
                    _ => mime_of(&[]),
                };
                return Some((p, mime));
            }
        }
        None
    }

    fn read_cached(&self, stem: &str) -> Option<(Vec<u8>, &'static str)> {
        let (path, mime) = self.find(stem)?;
        let bytes = std::fs::read(&path).ok()?;
        // Refresh mtime so the LRU sweep keeps recently used images.
        let _ = filetime_touch(&path);
        let mime = if mime.starts_with("application/json") || mime.starts_with("text/plain") {
            mime
        } else {
            mime_of(&bytes)
        };
        Some((bytes, mime))
    }

    fn write(&self, stem: &str, ext: &str, bytes: &[u8]) {
        let path = self.dir.join(format!("{stem}.{ext}"));
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, &path))
            .is_err()
        {
            tracing::debug!(path = %path.display(), "cannot write image cache");
            return;
        }
        let total = self
            .written
            .fetch_add(bytes.len() as u64, Ordering::Relaxed)
            + bytes.len() as u64;
        if total >= SWEEP_EVERY {
            self.written.store(0, Ordering::Relaxed);
            self.sweep();
        }
    }

    async fn download(&self, url: &str) -> Result<Vec<u8>> {
        let res = self.http.get(url).send().await?.error_for_status()?;
        Ok(res.bytes().await?.to_vec())
    }

    /// Changes the size limit (bytes) and trims the cache if needed.
    pub fn set_limit(&self, limit: u64) {
        self.limit.store(limit, Ordering::Relaxed);
        self.sweep();
    }

    /// Bytes used on disk.
    pub fn total_size(&self) -> u64 {
        std::fs::read_dir(&self.dir)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok()?.metadata().ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    }

    /// Disk path of `url` at `px`, downloading it first if needed (for the OS
    /// media widget, which wants a `file://` cover).
    pub async fn file(&self, url: &str, px: u32) -> Result<PathBuf> {
        self.get(url, px).await?;
        let stem = format!("{}_{}", key(url), normalize_size(px));
        self.find(&stem)
            .map(|(p, _)| p)
            .ok_or_else(|| Error::Io(std::io::Error::other("image vanished from the cache")))
    }

    /// The image at `url` resized to `px` (normalized). Served from disk when cached.
    pub async fn get(&self, url: &str, px: u32) -> Result<(Vec<u8>, &'static str)> {
        let px = normalize_size(px);
        let stem = format!("{}_{px}", key(url));
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let bytes = self.download(&sized_url(url, px)).await?;
        let mime = mime_of(&bytes);
        self.write(&stem, ext_of(mime), &bytes);
        Ok((bytes, mime))
    }

    /// 64 px blurred version for background fields (never `filter: blur()` in CSS).
    pub async fn blur(&self, url: &str) -> Result<(Vec<u8>, &'static str)> {
        let stem = format!("{}_blur", key(url));
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let (src, _) = self.get(url, 64).await?;
        let out = tokio::task::spawn_blocking(move || crate::art::blur(&src))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        self.write(&stem, "png", &out);
        Ok((out, "image/png"))
    }

    /// Aurora blob of one color (`rrggbb`), cached by color.
    pub async fn blob(&self, color: [u8; 3]) -> Result<(Vec<u8>, &'static str)> {
        let stem = format!("blob_{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let out = tokio::task::spawn_blocking(move || crate::art::blob(color))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        self.write(&stem, "png", &out);
        Ok((out, "image/png"))
    }

    /// Two-color version (`dark` → `light`) at `px`, for themes like Punk Zine.
    pub async fn duotone(
        &self,
        url: &str,
        px: u32,
        dark: [u8; 3],
        light: [u8; 3],
    ) -> Result<(Vec<u8>, &'static str)> {
        let px = normalize_size(px);
        let hexes = |c: [u8; 3]| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let stem = format!("{}_duo_{}{}_{px}", key(url), hexes(dark), hexes(light));
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let (src, _) = self.get(url, px).await?;
        let out = tokio::task::spawn_blocking(move || crate::art::duotone(&src, px, dark, light))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        self.write(&stem, "jpg", &out);
        Ok((out, "image/jpeg"))
    }

    /// ASCII art `cols` characters wide (text), for the Terminal theme.
    pub async fn ascii(&self, url: &str, cols: u32) -> Result<(Vec<u8>, &'static str)> {
        let cols = cols.clamp(8, 160);
        let stem = format!("{}_ascii_{cols}", key(url));
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let (src, _) = self.get(url, 256).await?;
        let art = tokio::task::spawn_blocking(move || crate::art::ascii(&src, cols))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        self.write(&stem, "txt", art.as_bytes());
        Ok((art.into_bytes(), "text/plain; charset=utf-8"))
    }

    /// Dominant colors (JSON) for the dynamic accent.
    pub async fn palette(&self, url: &str) -> Result<(Vec<u8>, &'static str)> {
        let stem = format!("{}_palette", key(url));
        if let Some(hit) = self.read_cached(&stem) {
            return Ok(hit);
        }
        let (src, _) = self.get(url, 64).await?;
        let palette = tokio::task::spawn_blocking(move || crate::art::palette(&src))
            .await
            .map_err(|e| Error::Invalid(e.to_string()))??;
        let json = serde_json::to_vec(&palette)?;
        self.write(&stem, "json", &json);
        Ok((json, "application/json"))
    }

    /// Deletes the least recently used files until under the limit.
    pub fn sweep(&self) {
        let Ok(dir) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = dir
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file().then(|| {
                    (
                        e.path(),
                        m.len(),
                        m.modified().unwrap_or(std::time::UNIX_EPOCH),
                    )
                })
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        let limit = self.limit.load(Ordering::Relaxed);
        if total <= limit {
            return;
        }
        files.sort_by_key(|f| f.2);
        let target = limit / 10 * 9;
        for (path, size, _) in files {
            if total <= target {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= size;
            }
        }
    }

    pub fn clear(&self) -> Result<()> {
        for e in std::fs::read_dir(&self.dir)?.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
        Ok(())
    }
}

/// Updates a file's modification time to now.
fn filetime_touch(path: &Path) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().append(true).open(path)?;
    f.set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_up() {
        assert_eq!(normalize_size(10), 64);
        assert_eq!(normalize_size(200), 256);
        assert_eq!(normalize_size(4000), 1024);
    }

    #[test]
    fn url_roundtrip_and_validation() {
        let url = "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj";
        assert_eq!(decode_url(&encode_url(url)).unwrap(), url);
        assert!(decode_url(&encode_url("file:///etc/passwd")).is_err());
        assert!(decode_url("!!!").is_err());
    }

    #[test]
    fn googleusercontent_sizing() {
        assert_eq!(
            sized_url("https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", 256),
            "https://lh3.googleusercontent.com/abc=w256-h256-l90-rj"
        );
        assert_eq!(
            sized_url("https://yt3.ggpht.com/xyz=s88-c-k", 128),
            "https://yt3.ggpht.com/xyz=w128-h128-l90-rj"
        );
    }

    #[test]
    fn ytimg_sizing() {
        assert_eq!(
            sized_url("https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=x", 128),
            "https://i.ytimg.com/vi/abc/mqdefault.jpg"
        );
    }

    /// Serves a tiny PNG on every request and counts hits.
    fn serve_png() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 40]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                counter.fetch_add(1, Ordering::SeqCst);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&png);
            }
        });
        (format!("http://{addr}/cover.png"), hits)
    }

    #[tokio::test]
    async fn second_visit_is_served_from_disk() {
        let (url, hits) = serve_png();
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), reqwest::Client::new(), DEFAULT_LIMIT).unwrap();
        let (a, mime) = cache.get(&url, 200).await.unwrap();
        assert_eq!(mime, "image/png");
        let (b, _) = cache.get(&url, 256).await.unwrap(); // same normalized size
        assert_eq!(a, b);
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "second request hit the network"
        );
        // Derivatives reuse the cached 64 px source and are cached themselves.
        cache.blur(&url).await.unwrap();
        let (json, mime) = cache.palette(&url).await.unwrap();
        assert_eq!(mime, "application/json");
        assert!(String::from_utf8(json).unwrap().contains("accent"));
        cache.palette(&url).await.unwrap();
        assert_eq!(
            hits.load(Ordering::SeqCst),
            2,
            "only the 64 px source was fetched once more"
        );
    }

    #[test]
    fn mime_sniffing() {
        assert_eq!(mime_of(&[0xFF, 0xD8, 0xFF]), "image/jpeg");
        assert_eq!(mime_of(b"\x89PNG\r\n"), "image/png");
    }
}
