//! ffmpeg on demand (docs/specs/downloads.md), only for MP3: Opus is remuxed
//! natively and M4A needs nothing. On Windows the BtbN "lgpl-shared" build is
//! downloaded from GitHub (checksum from its `checksums.sha256`) and its
//! `bin/` extracted to `<app_data>/bin/ffmpeg/`; elsewhere the system ffmpeg
//! (in `PATH`) is used.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::{Error, Result};

const RELEASE: &str = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/";
const ASSET: &str = "ffmpeg-master-latest-win64-lgpl-shared.zip";
/// Shown before asking the user (MB, rounded).
pub const DOWNLOAD_MB: u32 = 80;
const TRANSCODE_TIMEOUT: Duration = Duration::from_secs(600);

fn err(e: impl std::fmt::Display) -> Error {
    Error::Io(std::io::Error::other(format!("ffmpeg: {e}")))
}

fn command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: no console flash.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Finds `name` in a `sha256sum`-style listing.
pub fn checksum_for<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then_some(hash.trim())
    })
}

/// Extracts every file under a `…/bin/` folder of the ZIP into `dest`.
pub fn extract_bin(zip_bytes: &[u8], dest: &Path) -> Result<usize> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(err)?;
    std::fs::create_dir_all(dest)?;
    let mut n = 0;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(err)?;
        let Some(name) = file.enclosed_name() else {
            continue;
        };
        let in_bin = name
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|d| d == "bin");
        if !file.is_file() || !in_bin {
            continue;
        }
        let Some(file_name) = name.file_name() else {
            continue;
        };
        // ffmpeg itself and its libraries; not ffplay/ffprobe.
        let lower = file_name.to_string_lossy().to_ascii_lowercase();
        let wanted = lower == "ffmpeg.exe"
            || lower == "ffmpeg"
            || lower.ends_with(".dll")
            || lower.contains(".so");
        if !wanted {
            continue;
        }
        let mut bytes = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut bytes)?;
        std::fs::write(dest.join(file_name), bytes)?;
        n += 1;
    }
    Ok(n)
}

pub struct Ffmpeg {
    managed: PathBuf,
    http: reqwest::Client,
    busy: Mutex<()>,
}

impl Ffmpeg {
    /// `bin_dir` is `<app_data>/bin`.
    pub fn new(bin_dir: &Path, http: reqwest::Client) -> Self {
        Self {
            managed: bin_dir.join("ffmpeg"),
            http,
            busy: Mutex::new(()),
        }
    }

    fn managed_exe(&self) -> PathBuf {
        self.managed.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        })
    }

    /// The binary to run: ours, else one in `PATH`.
    pub fn binary(&self) -> Option<PathBuf> {
        let own = self.managed_exe();
        if own.is_file() {
            return Some(own);
        }
        let exe = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        std::env::var_os("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .map(|d| d.join(exe))
            .find(|p| p.is_file())
    }

    pub fn is_available(&self) -> bool {
        self.binary().is_some()
    }

    /// Whether this platform can download it (otherwise: install it system-wide).
    pub fn can_install() -> bool {
        cfg!(all(windows, target_arch = "x86_64"))
    }

    /// Downloads, verifies and extracts ffmpeg (Windows x64).
    pub async fn install(&self) -> Result<()> {
        let _guard = self.busy.lock().await;
        if self.managed_exe().is_file() {
            return Ok(());
        }
        if !Self::can_install() {
            return Err(err("install ffmpeg with your system's package manager"));
        }
        let get = |name: &str| {
            let url = format!("{RELEASE}{name}");
            let http = self.http.clone();
            async move {
                http.get(url)
                    .timeout(Duration::from_secs(900))
                    .send()
                    .await
                    .map_err(err)?
                    .error_for_status()
                    .map_err(err)?
                    .bytes()
                    .await
                    .map_err(err)
            }
        };
        let sums = get("checksums.sha256").await?;
        let expected = checksum_for(&String::from_utf8_lossy(&sums), ASSET)
            .ok_or_else(|| err(format!("{ASSET} missing from checksums")))?
            .to_lowercase();
        let zip = get(ASSET).await?;
        let actual: String = Sha256::digest(&zip)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != expected {
            return Err(err("checksum mismatch"));
        }
        let dest = self.managed.clone();
        let tmp = self.managed.with_extension("partial");
        let tmp2 = tmp.clone();
        let n = tokio::task::spawn_blocking(move || {
            let _ = std::fs::remove_dir_all(&tmp2);
            extract_bin(&zip, &tmp2)
        })
        .await
        .map_err(err)??;
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&tmp, &dest)?;
        tracing::info!(files = n, "ffmpeg installed");
        Ok(())
    }

    /// `input` → MP3 (LAME VBR, best quality: `-q:a 0`), without video or old tags.
    pub async fn to_mp3(&self, input: &Path, output: &Path) -> Result<()> {
        let bin = self.binary().ok_or_else(|| err("not installed"))?;
        let child = command(&bin)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(input)
            .args([
                "-vn",
                "-map_metadata",
                "-1",
                "-c:a",
                "libmp3lame",
                "-q:a",
                "0",
            ])
            .arg(output)
            .spawn()
            .map_err(err)?;
        let out = tokio::time::timeout(TRANSCODE_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| err("timed out"))?
            .map_err(err)?;
        if !out.status.success() {
            return Err(err(String::from_utf8_lossy(&out.stderr).trim().to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn checksums_by_name() {
        let sums = "aa11  ffmpeg-a.zip\nbb22 *ffmpeg-master-latest-win64-lgpl-shared.zip\n";
        assert_eq!(checksum_for(sums, ASSET), Some("bb22"));
        assert_eq!(checksum_for(sums, "x.zip"), None);
    }

    #[test]
    fn only_bin_files_are_extracted() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [
                ("ffmpeg-x/bin/ffmpeg.exe", b"exe".as_slice()),
                ("ffmpeg-x/bin/avcodec-61.dll", b"dll"),
                ("ffmpeg-x/bin/ffplay.exe", b"play"),
                ("ffmpeg-x/doc/readme.txt", b"doc"),
                ("../evil/bin/x.dll", b"no"),
            ] {
                z.start_file(name, o).unwrap();
                z.write_all(body).unwrap();
            }
            z.finish().unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let n = extract_bin(buf.get_ref(), dir.path()).unwrap();
        assert_eq!(n, 2);
        assert!(dir.path().join("ffmpeg.exe").is_file());
        assert!(!dir.path().join("readme.txt").exists());
        assert!(!dir.path().join("x.dll").exists());
    }
}
