//! yt-dlp manager and fallback route. The binary is downloaded at runtime from
//! the official GitHub release, verified against `SHA2-256SUMS`, and updated
//! with `yt-dlp -U` when the last check is older than 7 days.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sonora_common::cache::unix_now;
use sonora_common::stream::{Codec, ResolveRoute, ResolvedStream};
use specta::Type;
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::innertube::url_expiry;
use crate::{AudioPrefs, ResolveError};

const RELEASE_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(20);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(120);
pub const UPDATE_EVERY: Duration = Duration::from_secs(7 * 24 * 3600);

/// Release asset for the running platform.
pub fn asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("yt-dlp.exe"),
        ("windows", "aarch64") => Some("yt-dlp_arm64.exe"),
        ("windows", "x86") => Some("yt-dlp_x86.exe"),
        ("macos", _) => Some("yt-dlp_macos"),
        ("linux", "x86_64") => Some("yt-dlp_linux"),
        ("linux", "aarch64") => Some("yt-dlp_linux_aarch64"),
        _ => None,
    }
}

/// Finds the checksum of `asset` in a `SHA2-256SUMS` file.
pub fn checksum_for<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (hash, name) = l.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == asset).then_some(hash.trim())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
pub struct ToolStatus {
    pub installed: bool,
    pub version: Option<String>,
    /// Unix seconds of the last install/update check.
    pub checked_at: Option<i64>,
}

pub struct YtDlp {
    bin: PathBuf,
    state_file: PathBuf,
    http: reqwest::Client,
    /// Serializes install/update so two callers don't download twice.
    busy: Mutex<()>,
}

fn command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: no console flash when the GUI app spawns yt-dlp.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

impl YtDlp {
    /// `bin_dir` is `<app_data>/bin`.
    pub fn new(bin_dir: &Path, http: reqwest::Client) -> Self {
        let exe = if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        };
        Self {
            bin: bin_dir.join(exe),
            state_file: bin_dir.join("yt-dlp.json"),
            http,
            busy: Mutex::new(()),
        }
    }

    pub fn is_installed(&self) -> bool {
        self.bin.is_file()
    }

    fn read_state(&self) -> ToolStatus {
        std::fs::read(&self.state_file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write_state(&self, version: Option<String>) {
        let state = ToolStatus {
            installed: self.is_installed(),
            version,
            checked_at: Some(unix_now()),
        };
        if let Ok(json) = serde_json::to_vec_pretty(&state)
            && let Err(e) = std::fs::write(&self.state_file, json)
        {
            tracing::warn!("cannot write yt-dlp state: {e}");
        }
    }

    pub fn status(&self) -> ToolStatus {
        let mut s = self.read_state();
        s.installed = self.is_installed();
        s
    }

    async fn run(
        &self,
        args: &[&str],
        timeout: Duration,
    ) -> Result<std::process::Output, ResolveError> {
        let child = command(&self.bin)
            .args(args)
            .spawn()
            .map_err(|e| ResolveError::YtDlp(format!("cannot start yt-dlp: {e}")))?;
        tokio::time::timeout(timeout, child.wait_with_output())
            .await
            .map_err(|_| ResolveError::YtDlp("yt-dlp timed out".into()))?
            .map_err(|e| ResolveError::YtDlp(e.to_string()))
    }

    pub async fn version(&self) -> Option<String> {
        let out = self
            .run(&["--version"], Duration::from_secs(15))
            .await
            .ok()?;
        let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!v.is_empty()).then_some(v)
    }

    /// Downloads and verifies the binary. Returns its version.
    pub async fn install(&self) -> Result<String, ResolveError> {
        let _guard = self.busy.lock().await;
        let asset =
            asset_name().ok_or_else(|| ResolveError::YtDlp("unsupported platform".into()))?;
        let get = |name: &str| {
            let url = format!("{RELEASE_BASE}{name}");
            let http = self.http.clone();
            async move {
                let res = http
                    .get(url)
                    .timeout(Duration::from_secs(300))
                    .send()
                    .await
                    .map_err(|e| ResolveError::Network(e.to_string()))?
                    .error_for_status()
                    .map_err(|e| ResolveError::Network(e.to_string()))?;
                res.bytes()
                    .await
                    .map_err(|e| ResolveError::Network(e.to_string()))
            }
        };
        let sums = get("SHA2-256SUMS").await?;
        let sums = String::from_utf8_lossy(&sums);
        let expected = checksum_for(&sums, asset)
            .ok_or_else(|| ResolveError::YtDlp(format!("{asset} missing from SHA2-256SUMS")))?
            .to_lowercase();
        let bytes = get(asset).await?;
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(ResolveError::YtDlp(format!(
                "checksum mismatch for {asset}"
            )));
        }

        let dir = self
            .bin
            .parent()
            .ok_or_else(|| ResolveError::YtDlp("bad bin path".into()))?;
        std::fs::create_dir_all(dir).map_err(|e| ResolveError::YtDlp(e.to_string()))?;
        let tmp = self.bin.with_extension("download");
        std::fs::write(&tmp, &bytes).map_err(|e| ResolveError::YtDlp(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| ResolveError::YtDlp(e.to_string()))?;
        }
        std::fs::rename(&tmp, &self.bin).map_err(|e| ResolveError::YtDlp(e.to_string()))?;
        drop(_guard);

        let version = self.version().await.unwrap_or_else(|| "unknown".into());
        self.write_state(Some(version.clone()));
        tracing::info!(version, "yt-dlp installed");
        Ok(version)
    }

    /// Installs if missing; otherwise runs `-U` when the last check is older than `max_age`.
    pub async fn ensure_fresh(&self, max_age: Duration) -> Result<(), ResolveError> {
        if !self.is_installed() {
            self.install().await?;
            return Ok(());
        }
        let checked = self.read_state().checked_at.unwrap_or(0);
        if unix_now() - checked < max_age.as_secs() as i64 {
            return Ok(());
        }
        self.update().await
    }

    pub async fn update(&self) -> Result<(), ResolveError> {
        let _guard = self.busy.lock().await;
        let out = self.run(&["-U", "--no-warnings"], UPDATE_TIMEOUT).await?;
        drop(_guard);
        if !out.status.success() {
            tracing::warn!(stderr = %String::from_utf8_lossy(&out.stderr), "yt-dlp -U failed");
        }
        let version = self.version().await;
        self.write_state(version);
        Ok(())
    }

    /// Fallback route: `yt-dlp -J` and parse the chosen format.
    pub async fn resolve(
        &self,
        video_id: &str,
        prefs: &AudioPrefs,
    ) -> Result<ResolvedStream, ResolveError> {
        if !self.is_installed() {
            return Err(ResolveError::YtDlp("yt-dlp not installed".into()));
        }
        let format = if prefs.low_bitrate {
            "139/worstaudio[ext=m4a]/140/bestaudio"
        } else if prefs.prefer_opus {
            "251/141/140/bestaudio"
        } else {
            "bestaudio[ext=m4a]/bestaudio"
        };
        let url = format!("https://music.youtube.com/watch?v={video_id}");
        let out = self
            .run(
                &["-J", "--no-playlist", "--no-warnings", "-f", format, &url],
                RESOLVE_TIMEOUT,
            )
            .await?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let line = err
                .lines()
                .rev()
                .find(|l| l.contains("ERROR"))
                .unwrap_or("yt-dlp failed");
            return Err(ResolveError::YtDlp(line.trim().to_owned()));
        }
        let json: Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| ResolveError::YtDlp(format!("invalid yt-dlp JSON: {e}")))?;
        parse_ytdlp(&json, unix_now())
    }
}

/// Parses `yt-dlp -J` output (the selected format is merged into the top level).
pub fn parse_ytdlp(json: &Value, now: i64) -> Result<ResolvedStream, ResolveError> {
    let get_str = |k: &str| json.get(k).and_then(Value::as_str);
    let url =
        get_str("url").ok_or_else(|| ResolveError::YtDlp("no url in yt-dlp output".into()))?;
    let acodec = get_str("acodec").unwrap_or("");
    let ext = get_str("ext").unwrap_or("");
    let codec = if acodec.contains("opus") {
        Codec::Opus
    } else if acodec.contains("mp4a") || ext == "m4a" {
        Codec::Aac
    } else {
        Codec::Other
    };
    let headers = json
        .get("http_headers")
        .and_then(Value::as_object)
        .map(|h| {
            h.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    Ok(ResolvedStream {
        url: url.to_owned(),
        headers,
        mime: format!("audio/{ext}; codecs=\"{acodec}\""),
        codec,
        itag: get_str("format_id").and_then(|f| f.parse().ok()),
        bitrate: json
            .get("abr")
            .and_then(Value::as_f64)
            .map_or(0, |kbps| (kbps * 1000.0) as u32),
        content_length: json
            .get("filesize")
            .and_then(Value::as_u64)
            .or_else(|| json.get("filesize_approx").and_then(Value::as_u64)),
        duration_ms: json
            .get("duration")
            .and_then(Value::as_f64)
            .map(|s| (s * 1000.0) as u64),
        loudness_db: None,
        expires_at: url_expiry(url).unwrap_or(now + 6 * 3600),
        via: ResolveRoute::YtDlp,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_checksums() {
        let sums = "aaa  yt-dlp\nbbb  yt-dlp.exe\nccc *yt-dlp_macos\n";
        assert_eq!(checksum_for(sums, "yt-dlp.exe"), Some("bbb"));
        assert_eq!(checksum_for(sums, "yt-dlp_macos"), Some("ccc"));
        assert_eq!(checksum_for(sums, "yt-dlp_linux"), None);
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parses_ytdlp_json() {
        let j = json!({
            "url": "https://rr3.googlevideo.com/videoplayback?expire=1790000000&itag=140",
            "format_id": "140", "ext": "m4a", "acodec": "mp4a.40.2", "abr": 129.5,
            "filesize": 3_449_447u64, "duration": 212.0,
            "http_headers": {"User-Agent": "UA", "Accept": "*/*"}
        });
        let s = parse_ytdlp(&j, 0).unwrap();
        assert_eq!(s.codec, Codec::Aac);
        assert_eq!(s.itag, Some(140));
        assert_eq!(s.bitrate, 129_500);
        assert_eq!(s.duration_ms, Some(212_000));
        assert_eq!(s.expires_at, 1_790_000_000);
        assert!(
            s.headers
                .iter()
                .any(|(k, v)| k == "User-Agent" && v == "UA")
        );
        assert_eq!(s.via, ResolveRoute::YtDlp);
    }
}
