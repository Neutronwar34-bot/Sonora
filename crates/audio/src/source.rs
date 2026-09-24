//! Media sources for the decoder: local files and `HttpRangeSource`, which
//! streams a URL with HTTP range requests (≤ 10 MB each, as YouTube throttles
//! bigger ranges) into an in-memory buffer while the decoder reads from it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use symphonia::core::io::MediaSource;

use crate::{AudioError, Result};

/// Maximum bytes per range request.
pub const MAX_RANGE: u64 = 10 * 1024 * 1024;
/// Download bookkeeping granularity.
const BLOCK: u64 = 64 * 1024;
/// How long a read waits for missing bytes before failing.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// A seek further than this from the download cursor restarts the download there.
const RESTART_DISTANCE: u64 = 256 * 1024;

pub fn open_file(path: &Path) -> Result<Box<dyn MediaSource>> {
    let f = File::open(path).map_err(|e| AudioError::File(format!("{}: {e}", path.display())))?;
    Ok(Box::new(f))
}

struct Buffer {
    data: Vec<u8>,
    have: Vec<bool>,
    /// Set when the downloader gives up (e.g. 403): readers fail instead of waiting.
    error: Option<String>,
}

impl Buffer {
    fn block_ready(&self, block: usize) -> bool {
        self.have.get(block).copied().unwrap_or(true)
    }

    fn range_ready(&self, start: u64, end: u64) -> bool {
        let first = (start / BLOCK) as usize;
        let last = ((end.max(start + 1) - 1) / BLOCK) as usize;
        (first..=last).all(|b| self.block_ready(b))
    }

    fn complete(&self) -> bool {
        self.have.iter().all(|h| *h)
    }
}

/// Called once with the full content when the download completes.
pub type OnComplete = Box<dyn FnOnce(Vec<u8>) + Send>;

struct Shared {
    buf: Mutex<Buffer>,
    cond: Condvar,
    len: u64,
    /// Where the reader wants data next; the downloader follows it.
    want: AtomicU64,
    stop: AtomicBool,
    requests: AtomicU64,
}

/// Blocking `Read + Seek` over an HTTP resource that supports ranges.
pub struct HttpRangeSource {
    shared: Arc<Shared>,
    pos: u64,
}

impl Drop for HttpRangeSource {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.cond.notify_all();
    }
}

fn parse_total(content_range: &str) -> Option<u64> {
    content_range.rsplit('/').next()?.trim().parse().ok()
}

impl HttpRangeSource {
    /// Opens `url`. `len` (e.g. `contentLength` from the resolver) avoids a probe;
    /// otherwise the first range response's `Content-Range` gives it.
    pub fn open(
        client: reqwest::blocking::Client,
        url: &str,
        headers: &[(String, String)],
        len: Option<u64>,
    ) -> Result<Self> {
        Self::open_full(client, url, headers, len, MAX_RANGE, None, None)
    }

    /// Opens with the first bytes already known (from the audio cache), so
    /// playback can start without waiting for the network, and a hook that
    /// receives the whole file once downloaded.
    pub fn open_seeded(
        client: reqwest::blocking::Client,
        url: &str,
        headers: &[(String, String)],
        len: Option<u64>,
        seed: Option<Vec<u8>>,
        on_complete: Option<OnComplete>,
    ) -> Result<Self> {
        Self::open_full(client, url, headers, len, MAX_RANGE, seed, on_complete)
    }

    /// Like [`open`](Self::open) with a custom range size (tests).
    pub fn open_with_range(
        client: reqwest::blocking::Client,
        url: &str,
        headers: &[(String, String)],
        len: Option<u64>,
        max_range: u64,
    ) -> Result<Self> {
        Self::open_full(client, url, headers, len, max_range, None, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn open_full(
        client: reqwest::blocking::Client,
        url: &str,
        headers: &[(String, String)],
        len: Option<u64>,
        max_range: u64,
        seed: Option<Vec<u8>>,
        on_complete: Option<OnComplete>,
    ) -> Result<Self> {
        let request = |start: u64, end: u64| {
            let mut req = client
                .get(url)
                .header("Range", format!("bytes={start}-{end}"));
            for (k, v) in headers {
                req = req.header(k, v);
            }
            req.send()
        };
        let len = match len {
            Some(l) => l,
            None => {
                let res = request(0, 0).map_err(|e| AudioError::Source(e.to_string()))?;
                res.headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_total)
                    .ok_or_else(|| AudioError::Source("server did not report length".into()))?
            }
        };
        let blocks = len.div_ceil(BLOCK) as usize;
        let mut data = vec![0; len as usize];
        let mut have = vec![false; blocks];
        if let Some(seed) = seed {
            let n = seed.len().min(len as usize);
            data[..n].copy_from_slice(&seed[..n]);
            // Only whole blocks count as present (the last one may be partial).
            for (b, h) in have.iter_mut().enumerate() {
                let end = ((b as u64 + 1) * BLOCK).min(len);
                *h = end <= n as u64;
            }
        }
        let shared = Arc::new(Shared {
            buf: Mutex::new(Buffer {
                data,
                have,
                error: None,
            }),
            cond: Condvar::new(),
            len,
            want: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            requests: AtomicU64::new(0),
        });
        let thread_shared = shared.clone();
        let url = url.to_owned();
        let headers = headers.to_vec();
        std::thread::Builder::new()
            .name("sonora-http-source".into())
            .spawn(move || {
                download(&thread_shared, &client, &url, &headers, max_range);
                if let Some(hook) = on_complete
                    && let Ok(buf) = thread_shared.buf.lock()
                    && buf.complete()
                {
                    let bytes = buf.data.clone();
                    drop(buf);
                    hook(bytes);
                }
            })
            .map_err(|e| AudioError::Source(e.to_string()))?;
        Ok(Self { shared, pos: 0 })
    }

    /// Number of range requests issued so far (diagnostics and tests).
    pub fn requests(&self) -> u64 {
        self.shared.requests.load(Ordering::Relaxed)
    }

    /// True once every byte has been downloaded.
    pub fn is_complete(&self) -> bool {
        self.shared
            .buf
            .lock()
            .map(|b| b.complete())
            .unwrap_or(false)
    }

    /// Copy of the full content once complete (used to populate the cache).
    pub fn complete_bytes(&self) -> Option<Vec<u8>> {
        let b = self.shared.buf.lock().ok()?;
        b.complete().then(|| b.data.clone())
    }
}

/// Finds the first missing block at or after `from`, wrapping to the start.
fn next_missing(buf: &Buffer, from: u64) -> Option<usize> {
    let start = (from / BLOCK) as usize;
    (start..buf.have.len())
        .chain(0..start)
        .find(|b| !buf.have[*b])
}

fn download(
    shared: &Shared,
    client: &reqwest::blocking::Client,
    url: &str,
    headers: &[(String, String)],
    max_range: u64,
) {
    let mut failures = 0;
    'outer: while !shared.stop.load(Ordering::Relaxed) {
        let want = shared.want.load(Ordering::Relaxed);
        let (start, end) = {
            let Ok(buf) = shared.buf.lock() else { return };
            let Some(block) = next_missing(&buf, want) else {
                return;
            };
            let start = block as u64 * BLOCK;
            // Extend the range over consecutive missing blocks, up to max_range.
            let mut end = start;
            let mut b = block;
            while b < buf.have.len() && !buf.have[b] && end - start < max_range {
                end = ((b as u64 + 1) * BLOCK).min(shared.len);
                b += 1;
            }
            (start, end - 1)
        };

        shared.requests.fetch_add(1, Ordering::Relaxed);
        let mut req = client
            .get(url)
            .header("Range", format!("bytes={start}-{end}"));
        for (k, v) in headers {
            req = req.header(k, v);
        }
        let mut res = match req.send().and_then(|r| r.error_for_status()) {
            Ok(r) => r,
            Err(e) => {
                failures += 1;
                let fatal = e.status().is_some_and(|s| s.is_client_error());
                if fatal || failures >= 3 {
                    if let Ok(mut buf) = shared.buf.lock() {
                        buf.error = Some(e.to_string());
                    }
                    shared.cond.notify_all();
                    return;
                }
                std::thread::sleep(Duration::from_millis(300 * failures));
                continue;
            }
        };
        failures = 0;

        let mut offset = start;
        let mut chunk = vec![0u8; 32 * 1024];
        loop {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            // The reader jumped far away: abandon this response and follow it.
            let want = shared.want.load(Ordering::Relaxed);
            if want + RESTART_DISTANCE < offset || want > offset + RESTART_DISTANCE {
                let far = shared
                    .buf
                    .lock()
                    .is_ok_and(|b| !b.range_ready(want, want + 1));
                if far {
                    continue 'outer;
                }
            }
            let n = match res.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => continue 'outer,
            };
            let Ok(mut buf) = shared.buf.lock() else {
                return;
            };
            let end_off = (offset + n as u64).min(shared.len);
            let len = (end_off - offset) as usize;
            buf.data[offset as usize..end_off as usize].copy_from_slice(&chunk[..len]);
            // Mark blocks fully covered by what arrived since `start` (block-aligned).
            for b in (start / BLOCK)..=(end_off / BLOCK) {
                let block_end = ((b + 1) * BLOCK).min(shared.len);
                if b * BLOCK >= start
                    && block_end <= end_off
                    && let Some(h) = buf.have.get_mut(b as usize)
                {
                    *h = true;
                }
            }
            drop(buf);
            shared.cond.notify_all();
            offset = end_off;
        }
    }
}

impl Read for HttpRangeSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.shared.len || out.is_empty() {
            return Ok(0);
        }
        let end = (self.pos + out.len() as u64).min(self.shared.len);
        // Only wait for the first block; return what's contiguous from there.
        let block_end = ((self.pos / BLOCK + 1) * BLOCK).min(end);
        self.shared.want.store(self.pos, Ordering::Relaxed);
        let lock = self
            .shared
            .buf
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        let (buf, timeout) = self
            .shared
            .cond
            .wait_timeout_while(lock, READ_TIMEOUT, |b| {
                b.error.is_none() && !b.range_ready(self.pos, block_end)
            })
            .map_err(|_| io::Error::other("poisoned"))?;
        if let Some(e) = &buf.error {
            return Err(io::Error::other(format!("download failed: {e}")));
        }
        if timeout.timed_out() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "network too slow"));
        }
        // Extend over consecutive ready blocks.
        let mut ready_end = block_end;
        while ready_end < end && buf.range_ready(ready_end, (ready_end + BLOCK).min(end)) {
            ready_end = (ready_end + BLOCK).min(end);
        }
        let n = (ready_end - self.pos) as usize;
        out[..n].copy_from_slice(&buf.data[self.pos as usize..ready_end as usize]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for HttpRangeSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let len = self.shared.len as i64;
        let target = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => len + d,
            SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if target < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start",
            ));
        }
        self.pos = target as u64;
        self.shared
            .want
            .store(self.pos.min(self.shared.len), Ordering::Relaxed);
        Ok(self.pos)
    }
}

impl MediaSource for HttpRangeSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.shared.len)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    /// Minimal HTTP/1.1 server with `Range` support, serving `body` forever.
    fn serve(body: Vec<u8>) -> (String, Arc<AtomicU64>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicU64::new(0));
        let counter = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let body = body.clone();
                let counter = counter.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(r) = line.to_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            range =
                                Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    counter.fetch_add(1, Ordering::SeqCst);
                    let (a, b) = range.unwrap_or((0, body.len() - 1));
                    let b = b.min(body.len() - 1);
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nConnection: close\r\n\r\n",
                        b - a + 1,
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body[a..=b]);
                });
            }
        });
        (format!("http://{addr}/audio"), hits)
    }

    fn body(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn reads_whole_resource_in_bounded_ranges() {
        let data = body(1_000_000);
        let (url, _) = serve(data.clone());
        let client = reqwest::blocking::Client::new();
        let mut src =
            HttpRangeSource::open_with_range(client, &url, &[], None, 128 * 1024).unwrap();
        assert_eq!(src.byte_len(), Some(1_000_000));
        let mut out = Vec::new();
        src.read_to_end(&mut out).unwrap();
        assert_eq!(out, data);
        // 1 MB in ≤128 KB ranges: at least 8 requests.
        assert!(src.requests() >= 8, "{} requests", src.requests());
        assert!(src.is_complete());
    }

    #[test]
    fn seek_reads_from_new_offset() {
        let data = body(3_000_000);
        let (url, _) = serve(data.clone());
        let client = reqwest::blocking::Client::new();
        let mut src =
            HttpRangeSource::open_with_range(client, &url, &[], Some(3_000_000), 256 * 1024)
                .unwrap();
        src.seek(SeekFrom::Start(2_500_000)).unwrap();
        let mut out = vec![0u8; 10_000];
        src.read_exact(&mut out).unwrap();
        assert_eq!(out, data[2_500_000..2_510_000]);
        src.seek(SeekFrom::Start(100)).unwrap();
        src.read_exact(&mut out).unwrap();
        assert_eq!(out, data[100..10_100]);
    }

    #[test]
    fn seeded_head_needs_no_request_and_completion_hook_fires() {
        let data = body(400_000);
        let (url, hits) = serve(data.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let client = reqwest::blocking::Client::new();
        // Seed 200 KB: 3 full 64 KB blocks count as present.
        let mut src = HttpRangeSource::open_seeded(
            client,
            &url,
            &[],
            Some(400_000),
            Some(data[..200_000].to_vec()),
            Some(Box::new(move |bytes| {
                let _ = tx.send(bytes);
            })),
        )
        .unwrap();
        let mut head = vec![0u8; 150_000];
        src.read_exact(&mut head).unwrap();
        assert_eq!(head, data[..150_000]);
        let full = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(full, data);
        // One range request for the part after the seed.
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn client_error_fails_reads_instead_of_hanging() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut tmp = [0u8; 1024];
                let _ = s.read(&mut tmp);
                let _ = s.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let client = reqwest::blocking::Client::new();
        let mut src =
            HttpRangeSource::open(client, &format!("http://{addr}/x"), &[], Some(1000)).unwrap();
        let mut out = [0u8; 10];
        let err = src.read(&mut out).unwrap_err();
        assert!(err.to_string().contains("download failed"), "{err}");
    }
}
