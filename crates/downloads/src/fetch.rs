//! Resumable download of a resolved stream into a `.part` file, in ranges of
//! at most 10 MB. A restart continues from the bytes already on disk.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use sonora_common::stream::ResolvedStream;

use crate::{Error, Result};

/// Bytes per range request (YouTube throttles or rejects larger ranges).
pub const CHUNK: u64 = 10 * 1024 * 1024;

/// Progress callback: `(bytes_done, bytes_total)`.
pub type Progress<'a> = &'a mut (dyn FnMut(u64, Option<u64>) + Send);

/// Downloads `stream` into `part`, appending to what is already there. Returns
/// the final size. `cancel` is checked between network reads.
pub async fn download(
    http: &reqwest::Client,
    stream: &ResolvedStream,
    part: &Path,
    cancel: &AtomicBool,
    progress: Progress<'_>,
) -> Result<u64> {
    let mut done = std::fs::metadata(part).map_or(0, |m| m.len());
    let total = stream.content_length;
    if let Some(t) = total
        && done > t
    {
        // A bigger file than the stream: stale leftovers, start over.
        std::fs::remove_file(part)?;
        done = 0;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)?;
    progress(done, total);

    loop {
        if total.is_some_and(|t| done >= t) {
            break;
        }
        let end = match total {
            Some(t) => (done + CHUNK).min(t) - 1,
            None => done + CHUNK - 1,
        };
        let mut req = http
            .get(&stream.url)
            .header("Range", format!("bytes={done}-{end}"));
        for (k, v) in &stream.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut res = req.send().await?;
        let status = res.status().as_u16();
        if status == 416 && total.is_none() {
            break; // Past the end of a stream of unknown length.
        }
        if status != 206 && status != 200 {
            return Err(Error::Status(status));
        }
        if status == 200 && done > 0 {
            // The server ignored the range: restart from zero.
            file.set_len(0)?;
            done = 0;
        }
        let before = done;
        while let Some(chunk) = res.chunk().await? {
            if cancel.load(Ordering::Relaxed) {
                file.flush()?;
                return Err(Error::Cancelled);
            }
            file.write_all(&chunk)?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        let got = done - before;
        if status == 200 || (total.is_none() && got < end - before + 1) {
            break; // Whole body, or a short last range.
        }
        if got == 0 {
            return Err(Error::Status(status)); // No progress: avoid looping forever.
        }
    }
    file.flush()?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use sonora_common::stream::{Codec, ResolveRoute};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Serves `body` honoring `Range: bytes=a-b`; counts requests.
    async fn serve(body: Vec<u8>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let body = body.clone();
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    counter.fetch_add(1, Ordering::SeqCst);
                    let range = req
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("Range: bytes=")
                                .or(l.strip_prefix("range: bytes="))
                        })
                        .and_then(|r| r.split_once('-'))
                        .map(|(a, b)| {
                            (
                                a.trim().parse::<usize>().unwrap(),
                                b.trim().parse::<usize>().unwrap(),
                            )
                        });
                    let (a, b) = range.unwrap_or((0, body.len() - 1));
                    let b = b.min(body.len() - 1);
                    let slice = &body[a..=b];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nConnection: close\r\n\r\n",
                        slice.len(),
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(slice).await;
                });
            }
        });
        (format!("http://{addr}/audio"), hits)
    }

    fn stream(url: String, len: u64) -> ResolvedStream {
        ResolvedStream {
            url,
            headers: vec![],
            mime: "audio/mp4".into(),
            codec: Codec::Aac,
            itag: Some(140),
            bitrate: 128_000,
            content_length: Some(len),
            duration_ms: None,
            loudness_db: None,
            expires_at: i64::MAX,
            via: ResolveRoute::Cache,
        }
    }

    #[tokio::test]
    async fn downloads_in_ranges_and_resumes() {
        let body: Vec<u8> = (0..(CHUNK as usize * 2 + 12_345))
            .map(|i| (i % 251) as u8)
            .collect();
        let (url, hits) = serve(body.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("x.m4a.part");
        // A previous run left the first 1000 bytes.
        std::fs::write(&part, &body[..1000]).unwrap();

        let http = reqwest::Client::new();
        let cancel = AtomicBool::new(false);
        let mut last = (0, None);
        let size = download(
            &http,
            &stream(url, body.len() as u64),
            &part,
            &cancel,
            &mut |d, t| last = (d, t),
        )
        .await
        .unwrap();
        assert_eq!(size, body.len() as u64);
        assert_eq!(std::fs::read(&part).unwrap(), body);
        assert_eq!(last, (body.len() as u64, Some(body.len() as u64)));
        // 3 ranges: 1000..10MB+999, then two more.
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn cancel_keeps_partial_data() {
        let body: Vec<u8> = vec![7; 300_000];
        let (url, _) = serve(body.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("y.part");
        let cancel = AtomicBool::new(true);
        let err = download(
            &reqwest::Client::new(),
            &stream(url, body.len() as u64),
            &part,
            &cancel,
            &mut |_, _| {},
        )
        .await
        .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert!(std::fs::metadata(&part).unwrap().len() < body.len() as u64);
    }
}
