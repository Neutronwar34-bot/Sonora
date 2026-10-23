//! YouTube on the TV, controlled from Sonora: the TV's YouTube app shows a
//! code under Settings → "Link with TV code"; with it Sonora pairs like the
//! YouTube phone app does (the "lounge" protocol) and then sends what to
//! play (the songs' YouTube ids) and play, pause, next, previous and stop.
//! Paired TVs are remembered (app_state); the lounge token is refreshed when
//! it expires.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

const PAIRING: &str = "https://www.youtube.com/api/lounge/pairing/get_screen";
const TOKENS: &str = "https://www.youtube.com/api/lounge/pairing/get_lounge_token_batch";
const BIND: &str = "https://www.youtube.com/api/lounge/bc/bind";
const KEY: &str = "tv.screens";
/// How Sonora shows up on the TV ("Sonora is connected").
const DEVICE_NAME: &str = "Sonora";

/// A paired TV.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct TvScreen {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Stored {
    screens: Vec<StoredScreen>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredScreen {
    id: String,
    name: String,
    token: String,
}

/// A live control session with one TV.
struct Session {
    screen: String,
    token: String,
    sid: String,
    gsession: String,
    rid: u32,
    ofs: u32,
    device_id: String,
}

#[derive(Default)]
pub struct Tv(Mutex<Option<Session>>);

fn err(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Network, e.to_string())
}

fn zx() -> String {
    format!("{:012x}", rand_u64() & 0xffff_ffff_ffff)
}

fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

async fn stored(app: &AppHandle) -> AppResult<Stored> {
    let db = app.state::<AppState>().db().await?;
    Ok(db
        .read(|c| sonora_library::app_state::get(c, KEY))?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

async fn save(app: &AppHandle, s: &Stored) -> AppResult<()> {
    let db = app.state::<AppState>().db().await?;
    let json = serde_json::to_string(s).unwrap_or_default();
    db.write(move |c| sonora_library::app_state::set(c, KEY, &json))
        .await?;
    Ok(())
}

/// Paired TVs.
pub async fn screens(app: &AppHandle) -> AppResult<Vec<TvScreen>> {
    Ok(stored(app)
        .await?
        .screens
        .into_iter()
        .map(|s| TvScreen {
            id: s.id,
            name: s.name,
        })
        .collect())
}

/// Pairs with the code the TV shows (12 digits; spaces are fine).
pub async fn pair(app: &AppHandle, code: &str) -> AppResult<TvScreen> {
    let code: String = code.chars().filter(char::is_ascii_digit).collect();
    if code.len() < 8 {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "the TV code is 12 digits",
        ));
    }
    #[derive(Deserialize)]
    struct Paired {
        screen: PairedScreen,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PairedScreen {
        screen_id: String,
        lounge_token: String,
        #[serde(default)]
        name: Option<String>,
    }
    let res = sonora_common::http::client()
        .post(PAIRING)
        .form(&[("pairing_code", code.as_str())])
        .send()
        .await
        .map_err(err)?;
    if !res.status().is_success() {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "the TV didn't accept that code (it changes every few minutes)",
        ));
    }
    let paired: Paired = res.json().await.map_err(err)?;
    let screen = StoredScreen {
        id: paired.screen.screen_id,
        name: paired
            .screen
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "YouTube en la TV".into()),
        token: paired.screen.lounge_token,
    };
    let mut all = stored(app).await?;
    all.screens.retain(|s| s.id != screen.id);
    all.screens.push(screen.clone());
    save(app, &all).await?;
    Ok(TvScreen {
        id: screen.id,
        name: screen.name,
    })
}

/// Forgets a paired TV.
pub async fn forget(app: &AppHandle, id: &str) -> AppResult<()> {
    let mut all = stored(app).await?;
    all.screens.retain(|s| s.id != id);
    save(app, &all).await?;
    if let Some(tv) = app.try_state::<Tv>()
        && let Ok(mut s) = tv.0.lock()
        && s.as_ref().is_some_and(|x| x.screen == id)
    {
        *s = None;
    }
    Ok(())
}

/// A fresh lounge token for `id` (they expire after a couple of weeks).
async fn refresh_token(app: &AppHandle, id: &str) -> AppResult<String> {
    #[derive(Deserialize)]
    struct Batch {
        screens: Vec<BatchScreen>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct BatchScreen {
        screen_id: String,
        lounge_token: String,
    }
    let batch: Batch = sonora_common::http::client()
        .post(TOKENS)
        .form(&[("screen_ids", id)])
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    let token = batch
        .screens
        .into_iter()
        .find(|s| s.screen_id == id)
        .map(|s| s.lounge_token)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "the TV is no longer paired"))?;
    let mut all = stored(app).await?;
    for s in &mut all.screens {
        if s.id == id {
            s.token.clone_from(&token);
        }
    }
    save(app, &all).await?;
    Ok(token)
}

/// The value after `"<key>","` in the bind answer (session ids come as
/// `["c","<SID>",...]` and `["S","<gsessionid>"]`).
fn field_after(body: &str, key: &str) -> Option<String> {
    let pat = format!("[\"{key}\",\"");
    let start = body.find(&pat)? + pat.len();
    let end = body[start..].find('"')? + start;
    Some(body[start..end].to_owned())
}

/// Opens a control session with the TV.
async fn bind(screen: &str, token: &str) -> AppResult<Session> {
    let device_id = format!("{:016x}", rand_u64());
    let rid = 1u32;
    let res = sonora_common::http::client()
        .post(BIND)
        .query(&[
            ("device", "REMOTE_CONTROL"),
            ("mdx-version", "3"),
            ("ui", "1"),
            ("v", "2"),
            ("name", DEVICE_NAME),
            ("app", "youtube-desktop"),
            ("loungeIdToken", token),
            ("id", device_id.as_str()),
            ("VER", "8"),
            ("CVER", "1"),
            ("RID", &rid.to_string()),
            ("zx", &zx()),
            ("t", "1"),
        ])
        .form(&[("count", "0")])
        .send()
        .await
        .map_err(err)?;
    let status = res.status();
    let body = res.text().await.map_err(err)?;
    if !status.is_success() {
        return Err(AppError::new(ErrorCode::Network, format!("TV {status}")));
    }
    let sid = field_after(&body, "c")
        .ok_or_else(|| AppError::new(ErrorCode::Network, "the TV didn't open a session"))?;
    let gsession = field_after(&body, "S").unwrap_or_default();
    Ok(Session {
        screen: screen.to_owned(),
        token: token.to_owned(),
        sid,
        gsession,
        rid,
        ofs: 0,
        device_id,
    })
}

/// Sends one command (`setPlaylist`, `play`, `pause`, `next`, `previous`,
/// `stopVideo`, `seekTo`) with its parameters.
async fn send(s: &mut Session, command: &str, params: &[(&str, String)]) -> AppResult<()> {
    s.rid += 1;
    let mut form: Vec<(String, String)> = vec![
        ("count".into(), "1".into()),
        ("ofs".into(), s.ofs.to_string()),
        ("req0__sc".into(), command.into()),
    ];
    form.extend(params.iter().map(|(k, v)| (format!("req0_{k}"), v.clone())));
    let res = sonora_common::http::client()
        .post(BIND)
        .query(&[
            ("device", "REMOTE_CONTROL"),
            ("name", DEVICE_NAME),
            ("app", "youtube-desktop"),
            ("loungeIdToken", s.token.as_str()),
            ("id", s.device_id.as_str()),
            ("VER", "8"),
            ("CVER", "1"),
            ("SID", s.sid.as_str()),
            ("gsessionid", s.gsession.as_str()),
            ("RID", &s.rid.to_string()),
            ("AID", "0"),
            ("zx", &zx()),
            ("t", "1"),
        ])
        .form(&form)
        .send()
        .await
        .map_err(err)?;
    if !res.status().is_success() {
        return Err(AppError::new(
            ErrorCode::Network,
            format!("TV {}", res.status()),
        ));
    }
    s.ofs += 1;
    Ok(())
}

/// Runs `command` on the TV `id`, binding (and refreshing the token) when
/// needed; a session that expired is opened again once.
async fn command(
    app: &AppHandle,
    id: &str,
    cmd: &str,
    params: Vec<(&str, String)>,
) -> AppResult<()> {
    let tv = app.state::<Tv>();
    let current = tv.0.lock().ok().and_then(|mut s| s.take());
    let mut session = match current.filter(|s| s.screen == id) {
        Some(s) => s,
        None => {
            let token = stored(app)
                .await?
                .screens
                .into_iter()
                .find(|s| s.id == id)
                .map(|s| s.token)
                .ok_or_else(|| AppError::new(ErrorCode::NotFound, "that TV isn't paired"))?;
            match bind(id, &token).await {
                Ok(s) => s,
                Err(_) => bind(id, &refresh_token(app, id).await?).await?,
            }
        }
    };
    if send(&mut session, cmd, &params).await.is_err() {
        // Expired session or token: a new one, once.
        let token = refresh_token(app, id)
            .await
            .unwrap_or(session.token.clone());
        session = bind(id, &token).await?;
        send(&mut session, cmd, &params).await?;
    }
    if let Ok(mut s) = tv.0.lock() {
        *s = Some(session);
    }
    Ok(())
}

/// Plays `video_ids` on the TV from `index` (the queue Sonora was playing).
pub async fn play(
    app: &AppHandle,
    id: &str,
    video_ids: &[String],
    index: usize,
    at_ms: u64,
) -> AppResult<()> {
    let first = video_ids
        .get(index)
        .ok_or_else(|| AppError::new(ErrorCode::InvalidInput, "nothing to play"))?;
    command(
        app,
        id,
        "setPlaylist",
        vec![
            ("videoId", first.clone()),
            ("currentTime", (at_ms / 1000).to_string()),
            ("currentIndex", index.to_string()),
            ("videoIds", video_ids.join(",")),
            ("listId", String::new()),
        ],
    )
    .await
}

/// Play, pause, next, previous or stop on the TV.
pub async fn control(app: &AppHandle, id: &str, action: &str) -> AppResult<()> {
    let cmd = match action {
        "play" => "play",
        "pause" => "pause",
        "next" => "next",
        "previous" => "previous",
        "stop" => "stopVideo",
        _ => return Err(AppError::new(ErrorCode::InvalidInput, "unknown TV action")),
    };
    command(app, id, cmd, Vec::new()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_are_read_from_the_bind_answer() {
        let body = ")]}'\n226\n[[0,[\"c\",\"9B1D2F\",\"\",8]],[1,[\"S\",\"GS-42\"]],[2,[\"loungeStatus\",{}]]]\n";
        assert_eq!(field_after(body, "c").as_deref(), Some("9B1D2F"));
        assert_eq!(field_after(body, "S").as_deref(), Some("GS-42"));
        assert_eq!(field_after(body, "X"), None);
        assert_eq!(zx().len(), 12);
    }
}
