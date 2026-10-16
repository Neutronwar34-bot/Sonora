//! The DJ's natural voice on the PC: Windows 10 only has robotic voices for
//! the WebView, so Sonora speaks with Piper (a free neural text-to-speech
//! engine, MIT) and a Mexican Spanish voice (`es_MX-claude-high`,
//! Apache-2.0). Both are downloaded the first time the DJ speaks (about
//! 85 MB, pinned and checked by SHA-256) and run offline. Lines are
//! synthesized ahead, when a set arrives, and kept as small WAV files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use sha2::{Digest, Sha256};
use sonora_common::paths::AppPaths;
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

const PIPER_ZIP: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";
const PIPER_ZIP_SHA: &str = "f3c58906402b24f3a96d92145f58acba6d86c9b5db896d207f78dc80811efcea";
/// The voice, from a fixed revision of `rhasspy/piper-voices`.
const VOICE_BASE: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/c10ece1aade47bb51c153c893d14e5bf8e5b7117/es/es_MX/claude/high/";
const VOICE: &str = "es_MX-claude-high.onnx";
const VOICE_SHA: &str = "3ef40a71ea63852cd8ab7e6fa7d2ecdcfa67a0b47c9c48e3f10e02ee02083ea0";
const VOICE_JSON_SHA: &str = "1afc81f703c0e4cb3b4d7c0dca096b8b54a98806807f0170cf5eb5557723c12d";
/// Clips kept (oldest removed first).
const CLIPS_MAX: usize = 300;

/// One install or synthesis at a time; the Piper that's running, and when
/// it was last used.
#[derive(Default)]
pub struct DjVoice(Mutex<(Option<Worker>, Option<std::time::Instant>)>);

fn dirs(app: &AppHandle) -> Option<(PathBuf, PathBuf)> {
    let paths = app.try_state::<AppPaths>()?;
    Some((
        paths.data.join("bin").join("piper"),
        paths.cache.join("dj-voice"),
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn clip_name(text: &str) -> String {
    format!("{}.wav", &sha256_hex(text.as_bytes())[..32])
}

async fn fetch(url: &str, sha: &str) -> Result<Vec<u8>, String> {
    let bytes = sonora_common::http::client()
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    let got = sha256_hex(&bytes);
    if got != sha {
        return Err(format!("{url}: checksum mismatch ({got})"));
    }
    Ok(bytes.to_vec())
}

fn installed(dir: &Path) -> bool {
    dir.join("piper").join("piper.exe").is_file()
        && dir.join(VOICE).is_file()
        && dir.join(format!("{VOICE}.json")).is_file()
}

/// Downloads Piper and the voice when missing.
async fn install(dir: &Path) -> Result<(), String> {
    if installed(dir) {
        return Ok(());
    }
    tracing::info!("downloading the DJ's natural voice");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if !dir.join("piper").join("piper.exe").is_file() {
        let zip = fetch(PIPER_ZIP, PIPER_ZIP_SHA).await?;
        let target = dir.to_owned();
        tokio::task::spawn_blocking(move || {
            zip::ZipArchive::new(std::io::Cursor::new(zip))
                .and_then(|mut a| a.extract(&target))
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())??;
    }
    for (name, sha) in [
        (VOICE.to_owned(), VOICE_SHA),
        (format!("{VOICE}.json"), VOICE_JSON_SHA),
    ] {
        if dir.join(&name).is_file() {
            continue;
        }
        let bytes = fetch(&format!("{VOICE_BASE}{name}"), sha).await?;
        // Written under another name first: a cut download never looks done.
        let part = dir.join(format!("{name}.part"));
        std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&part, dir.join(&name)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A running Piper with the voice loaded: each JSON line on its input
/// becomes a WAV file, and it answers with that file's path. Loading the
/// voice takes seconds, so it stays up while the DJ is in use.
struct Worker {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    stdout: tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>,
}

/// Piper exits after this long without lines (it holds ~150 MB).
const IDLE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn spawn_worker(dir: &Path) -> Result<Worker, String> {
    use tokio::io::AsyncBufReadExt;
    let mut cmd = tokio::process::Command::new(dir.join("piper").join("piper.exe"));
    cmd.arg("--model")
        .arg(dir.join(VOICE))
        .arg("--json-input")
        // A touch slower than the voice's default: easier to follow over music.
        .args(["--length_scale", "1.05", "--sentence_silence", "0.25"])
        .current_dir(dir.join("piper"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    // CREATE_NO_WINDOW: no console flash.
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdin = child.stdin.take().ok_or("no piper input")?;
    let stdout = child.stdout.take().ok_or("no piper output")?;
    Ok(Worker {
        child,
        stdin,
        stdout: tokio::io::BufReader::new(stdout).lines(),
    })
}

/// Synthesizes the `texts` that aren't ready yet.
async fn synthesize(
    worker: &mut Option<Worker>,
    dir: &Path,
    clips: &Path,
    texts: &[String],
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    std::fs::create_dir_all(clips).map_err(|e| e.to_string())?;
    for text in texts {
        let out = clips.join(clip_name(text));
        if text.trim().is_empty() || out.is_file() {
            continue;
        }
        if worker.is_none() {
            *worker = Some(spawn_worker(dir)?);
        }
        let Some(w) = worker.as_mut() else { continue };
        // Piper writes the file itself; a temporary name until it's done.
        let part = out.with_extension("part.wav");
        let line = serde_json::json!({ "text": text, "output_file": part.to_string_lossy() });
        let sent = async {
            w.stdin
                .write_all(format!("{line}\n").as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            w.stdin.flush().await.map_err(|e| e.to_string())?;
            match tokio::time::timeout(std::time::Duration::from_secs(60), w.stdout.next_line())
                .await
            {
                Ok(Ok(Some(_))) => Ok(()),
                Ok(Ok(None)) => Err("piper stopped".to_owned()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("piper took too long".to_owned()),
            }
        }
        .await;
        if let Err(e) = sent {
            if let Some(mut w) = worker.take() {
                let _ = w.child.kill().await;
            }
            return Err(e);
        }
        std::fs::rename(&part, &out).map_err(|e| e.to_string())?;
    }
    prune(clips);
    Ok(())
}

/// Keeps the newest `CLIPS_MAX` clips.
fn prune(clips: &Path) {
    let Ok(read) = std::fs::read_dir(clips) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = read
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= CLIPS_MAX {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - CLIPS_MAX] {
        let _ = std::fs::remove_file(path);
    }
}

fn voice(app: &AppHandle) -> Arc<DjVoice> {
    if let Some(v) = app.try_state::<Arc<DjVoice>>() {
        return v.inner().clone();
    }
    let v: Arc<DjVoice> = Arc::default();
    app.manage(v.clone());
    app.state::<Arc<DjVoice>>().inner().clone()
}

/// Gets the lines ready (installing the voice the first time).
pub async fn prepare(app: &AppHandle, texts: Vec<String>) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let (dir, clips) = dirs(app).ok_or("paths unavailable")?;
    let shared = voice(app);
    let mut state = shared.0.lock().await;
    install(&dir).await?;
    let started = state.0.is_none();
    let result = synthesize(&mut state.0, &dir, &clips, &texts).await;
    state.1 = Some(std::time::Instant::now());
    drop(state);
    if started {
        // Stops the worker once the DJ goes quiet for a while.
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let mut state = shared.0.lock().await;
                if state.0.is_none() {
                    return;
                }
                if state.1.is_some_and(|at| at.elapsed() > IDLE) {
                    if let Some(mut w) = state.0.take() {
                        let _ = w.child.kill().await;
                    }
                    return;
                }
            }
        });
    }
    result
}

/// The line as a WAV file in base64, synthesized now if it isn't ready.
/// `None` when the natural voice isn't available (the system voice speaks).
pub async fn clip(app: &AppHandle, text: String) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let (_, clips) = dirs(app)?;
    let path = clips.join(clip_name(&text));
    if !path.is_file()
        && let Err(e) = prepare(app, vec![text]).await
    {
        tracing::debug!("DJ voice: {e}");
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_named_by_their_text() {
        assert_eq!(clip_name("hola"), clip_name("hola"));
        assert_ne!(clip_name("hola"), clip_name("hola."));
        assert!(clip_name("x").ends_with(".wav"));
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
