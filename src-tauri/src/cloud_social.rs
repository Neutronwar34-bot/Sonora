//! Friends in the Sonora cloud (docs/specs/cloud.md): friend codes, what
//! each friend is listening to, shared playlists, Blend and Jam sessions.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonora_audio::PlaybackState;
use sonora_cloud::{Cloud, eq};
use sonora_common::Track;
use sonora_library::{cloud_store, playlists};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::cloud_account::{cloud, cloud_err};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::events::{LibraryChanged, LibraryScope};
use crate::player::queue::PlayContext;
use crate::player::{Player, PlayerStateView};
use crate::state::AppState;

/// "Listening now" older than this is not shown.
const NOW_PLAYING_FRESH_S: i64 = 20 * 60;
const BLEND_SIZE: usize = 50;
const BLEND_DAYS: i64 = 90;
/// How often a Jam follows the shared state.
const JAM_POLL: Duration = Duration::from_millis(1500);
/// A Jam member farther than this from the shared position seeks.
const JAM_TOLERANCE_MS: i64 = 2500;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct NowPlaying {
    pub track: Track,
    /// Unix seconds.
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct Friend {
    pub id: String,
    pub name: String,
    /// `accepted`, `incoming` (they asked) or `outgoing` (waiting for them).
    pub status: String,
    pub now_playing: Option<NowPlaying>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SharedPlaylist {
    pub id: String,
    pub name: String,
    pub owner_name: String,
    pub track_count: u32,
    /// Already saved in this library.
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct JamView {
    pub id: String,
    pub host_id: String,
    pub host_name: String,
    pub mine: bool,
    pub joined: bool,
    pub track: Option<Track>,
}

#[derive(Debug, Deserialize)]
struct FriendshipRow {
    user_id: String,
    friend_id: String,
    status: String,
}

#[derive(Debug, Deserialize)]
struct ProfileRow {
    id: String,
    display_name: String,
    now_playing: Option<Value>,
}

fn me(cloud: &Cloud) -> AppResult<String> {
    cloud
        .user_id()
        .ok_or_else(|| cloud_err(sonora_cloud::CloudError::NotSignedIn))
}

fn in_list(ids: &[String]) -> String {
    format!(
        "in.({})",
        ids.iter()
            .map(|i| sonora_cloud::encode(i))
            .collect::<Vec<_>>()
            .join(",")
    )
}

async fn profiles(cloud: &Cloud, ids: &[String]) -> AppResult<HashMap<String, ProfileRow>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<ProfileRow> = cloud
        .select(
            "profiles",
            &format!(
                "select=id,display_name,now_playing&id={}&order=id",
                in_list(ids)
            ),
        )
        .await
        .map_err(cloud_err)?;
    Ok(rows.into_iter().map(|r| (r.id.clone(), r)).collect())
}

// ------------------------------------------------------------------ friends

pub async fn friends(app: &AppHandle) -> AppResult<Vec<Friend>> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let rows: Vec<FriendshipRow> = cloud
        .select(
            "friendships",
            "select=user_id,friend_id,status&order=user_id,friend_id",
        )
        .await
        .map_err(cloud_err)?;
    // One entry per person; an accepted row in either direction wins.
    let mut status: HashMap<String, String> = HashMap::new();
    for r in rows {
        let (other, dir) = if r.user_id == me {
            (r.friend_id, "outgoing")
        } else {
            (r.user_id, "incoming")
        };
        let s = if r.status == "accepted" {
            "accepted"
        } else {
            dir
        };
        let entry = status.entry(other).or_insert_with(|| s.to_owned());
        if s == "accepted" {
            *entry = s.to_owned();
        }
    }
    let ids: Vec<String> = status.keys().cloned().collect();
    let names = profiles(&cloud, &ids).await?;
    let now = sonora_common::cache::unix_now();
    let mut out: Vec<Friend> = status
        .into_iter()
        .map(|(id, status)| {
            let p = names.get(&id);
            let now_playing = p
                .and_then(|p| p.now_playing.clone())
                .and_then(|v| serde_json::from_value::<NowPlaying>(v).ok())
                .filter(|n| status == "accepted" && now - n.at < NOW_PLAYING_FRESH_S);
            Friend {
                name: p.map(|p| p.display_name.clone()).unwrap_or_default(),
                id,
                status,
                now_playing,
            }
        })
        .collect();
    out.sort_by(|a, b| a.status.cmp(&b.status).then(a.name.cmp(&b.name)));
    Ok(out)
}

pub async fn add_friend(app: &AppHandle, code: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    cloud
        .rpc("add_friend_by_code", &json!({ "code": code.trim() }))
        .await
        .map(drop)
        .map_err(|e| AppError::new(ErrorCode::InvalidInput, e.to_string()))
}

pub async fn accept_friend(app: &AppHandle, friend_id: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    cloud
        .update(
            "friendships",
            &format!("user_id={}&friend_id={}", eq(friend_id), eq(&me)),
            &json!({ "status": "accepted" }),
        )
        .await
        .map_err(cloud_err)
}

pub async fn remove_friend(app: &AppHandle, friend_id: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let (a, b) = (sonora_cloud::encode(&me), sonora_cloud::encode(friend_id));
    cloud
        .delete(
            "friendships",
            &format!(
                "or=(and(user_id.eq.{a},friend_id.eq.{b}),and(user_id.eq.{b},friend_id.eq.{a}))"
            ),
        )
        .await
        .map_err(cloud_err)
}

// -------------------------------------------------------------- now playing

/// Publishes what is playing (at most on track changes and pauses).
pub fn start_presence(app: &AppHandle) {
    let Some(player) = app.try_state::<Arc<Player>>() else {
        return;
    };
    let last: Arc<Mutex<Option<(String, bool)>>> = Arc::default();
    let handle = app.clone();
    player.observe(move |view: &PlayerStateView| {
        let playing = matches!(view.status, PlaybackState::Playing);
        let key = view
            .current
            .as_ref()
            .map(|e| (e.track.video_id.clone(), playing));
        {
            let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
            if *l == key {
                return;
            }
            l.clone_from(&key);
        }
        let private = handle
            .try_state::<Arc<Player>>()
            .is_some_and(|p| p.private_session());
        let track = view
            .current
            .as_ref()
            .map(|e| e.track.clone())
            .filter(|_| playing && !private);
        let app = handle.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(cloud) = cloud(&app) else { return };
            let Some(me) = cloud.user_id() else { return };
            let value = track.map(|t| NowPlaying {
                track: t,
                at: sonora_common::cache::unix_now(),
            });
            let body = json!({ "now_playing": value });
            if let Err(e) = cloud
                .update("profiles", &format!("id={}", eq(&me)), &body)
                .await
            {
                tracing::debug!("now playing not published: {e}");
            }
        });
    });
}

// --------------------------------------------------------- shared playlists

#[derive(Debug, Deserialize)]
struct PlaylistRow {
    id: String,
    owner_id: String,
    name: String,
}

/// Playlists friends share with this account (not owned here).
pub async fn shared_with_me(app: &AppHandle) -> AppResult<Vec<SharedPlaylist>> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let rows: Vec<PlaylistRow> = cloud
        .select(
            "playlists",
            &format!(
                "select=id,owner_id,name&deleted=eq.false&owner_id=neq.{}&order=id",
                sonora_cloud::encode(&me)
            ),
        )
        .await
        .map_err(cloud_err)?;
    let owners: Vec<String> = rows
        .iter()
        .map(|r| r.owner_id.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let names = profiles(&cloud, &owners).await?;
    let db = app.state::<AppState>().db().await?;
    let mut out = Vec::new();
    for r in rows {
        // Only the number of rows matters.
        let items: Vec<Value> = cloud
            .select(
                "playlist_items",
                &format!(
                    "select=track_id&playlist_id={}&order=position,id",
                    eq(&r.id)
                ),
            )
            .await
            .map_err(cloud_err)?;
        let cid = r.id.clone();
        let saved = db.read(move |c| cloud_store::find(c, &cid))?.is_some();
        out.push(SharedPlaylist {
            owner_name: names
                .get(&r.owner_id)
                .map(|p| p.display_name.clone())
                .unwrap_or_default(),
            track_count: items.len() as u32,
            id: r.id,
            name: r.name,
            saved,
        });
    }
    Ok(out)
}

/// Saves a friend's shared playlist here (read-only copy kept in sync).
pub async fn save_shared(app: &AppHandle, cloud_id: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    let rows: Vec<PlaylistRow> = cloud
        .select(
            "playlists",
            &format!("select=id,owner_id,name&id={}", eq(cloud_id)),
        )
        .await
        .map_err(cloud_err)?;
    let row = rows
        .into_iter()
        .next()
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "playlist not shared"))?;
    let owner_name = profiles(&cloud, std::slice::from_ref(&row.owner_id))
        .await?
        .remove(&row.owner_id)
        .map(|p| p.display_name);
    let db = app.state::<AppState>().db().await?;
    let (cid, name, owner) = (row.id.clone(), row.name.clone(), row.owner_id.clone());
    db.write(move |c| {
        if cloud_store::find(c, &cid)?.is_some() {
            return Ok(());
        }
        let l = playlists::create(c, &name, None)?;
        cloud_store::link(c, &l, &cid, Some(&owner), owner_name.as_deref())
    })
    .await?;
    let _ = (LibraryChanged {
        scope: LibraryScope::Playlists,
        playlist_id: None,
    })
    .emit(app);
    crate::cloud_sync::run_once(app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

/// Shares a local playlist with all friends (`shared`), optionally letting
/// one friend edit it.
pub async fn share_playlist(
    app: &AppHandle,
    local_id: &str,
    shared: bool,
    editor: Option<String>,
) -> AppResult<()> {
    // Make sure it is in the cloud first.
    crate::cloud_sync::run_once(app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))?;
    let db = app.state::<AppState>().db().await?;
    let link = db
        .read(cloud_store::links)?
        .into_iter()
        .find(|l| l.local_id == local_id)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "playlist not uploaded yet"))?;
    if link.owner.is_some() {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "only the owner can share it",
        ));
    }
    let cloud = cloud(app)?;
    cloud
        .update(
            "playlists",
            &format!("id={}", eq(&link.cloud_id)),
            &json!({ "shared": shared }),
        )
        .await
        .map_err(cloud_err)?;
    if let Some(friend) = editor {
        cloud
            .upsert(
                "playlist_members",
                &json!([{ "playlist_id": link.cloud_id, "user_id": friend, "role": "editor" }]),
                "playlist_id,user_id",
            )
            .await
            .map_err(cloud_err)?;
    }
    Ok(())
}

// ------------------------------------------------------------------- blend

#[derive(Debug, Deserialize)]
struct PlayRow {
    user_id: String,
    track_id: String,
    track: Value,
}

/// Picks the Blend: songs both love first, then each one's favorites in
/// turn, without repeats.
pub fn blend(mine: &[(String, Track)], theirs: &[(String, Track)], size: usize) -> Vec<Track> {
    fn ranked(plays: &[(String, Track)]) -> Vec<(String, Track)> {
        let mut count: HashMap<&str, (usize, &Track)> = HashMap::new();
        for (id, t) in plays {
            count.entry(id).or_insert((0, t)).0 += 1;
        }
        let mut v: Vec<(String, Track, usize)> = count
            .into_iter()
            .map(|(id, (n, t))| (id.to_owned(), t.clone(), n))
            .collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        v.into_iter().map(|(id, t, _)| (id, t)).collect()
    }
    let a = ranked(mine);
    let b = ranked(theirs);
    let in_b: HashSet<&str> = b.iter().map(|(id, _)| id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, t) in a.iter().filter(|(id, _)| in_b.contains(id.as_str())) {
        if out.len() < size && seen.insert(id.clone()) {
            out.push(t.clone());
        }
    }
    let (mut ia, mut ib) = (a.iter(), b.iter());
    loop {
        let mut progressed = false;
        for (id, t) in [ia.next(), ib.next()].into_iter().flatten() {
            progressed = true;
            if out.len() < size && seen.insert(id.clone()) {
                out.push(t.clone());
            }
        }
        if !progressed || out.len() >= size {
            break;
        }
    }
    out
}

/// Makes (or refreshes) the Blend playlist with a friend. Returns its id.
pub async fn make_blend(app: &AppHandle, friend_id: &str) -> AppResult<String> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let since = crate::cloud_sync::iso8601(sonora_common::cache::unix_now() - BLEND_DAYS * 86_400);
    let rows: Vec<PlayRow> = cloud
        .select(
            "plays",
            &format!(
                "select=user_id,track_id,track&user_id={}&played_at=gte.{}&limit=10000",
                in_list(&[me.clone(), friend_id.to_owned()]),
                sonora_cloud::encode(&since)
            ),
        )
        .await
        .map_err(cloud_err)?;
    let mut mine = Vec::new();
    let mut theirs = Vec::new();
    for r in rows {
        let Ok(t) = serde_json::from_value::<Track>(r.track) else {
            continue;
        };
        if r.user_id == me {
            mine.push((r.track_id, t));
        } else {
            theirs.push((r.track_id, t));
        }
    }
    if theirs.is_empty() {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "your friend has no listens in the cloud yet",
        ));
    }
    let tracks = blend(&mine, &theirs, BLEND_SIZE);
    let names = profiles(&cloud, &[friend_id.to_owned()]).await?;
    let friend = names
        .get(friend_id)
        .map(|p| p.display_name.clone())
        .unwrap_or_default();
    let db = app.state::<AppState>().db().await?;
    let key = format!("blend:{friend_id}");
    let name = format!("Blend · {friend}");
    let id = db
        .write(move |c| playlists::upsert_system(c, &key, &name, None, &tracks))
        .await?;
    let _ = (LibraryChanged {
        scope: LibraryScope::Mixes,
        playlist_id: Some(id.clone()),
    })
    .emit(app);
    Ok(id)
}

// --------------------------------------------------------------------- jam

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct JamState {
    track: Option<Track>,
    position_ms: i64,
    playing: bool,
    /// Unix ms when this state was written.
    at: i64,
    /// Who wrote it (members don't react to their own changes).
    by: String,
}

#[derive(Debug, Deserialize)]
struct JamRow {
    id: String,
    host_id: String,
    state: Value,
    ended: bool,
}

#[derive(Default)]
struct JamLocal {
    id: Option<String>,
    last_seen: Option<JamState>,
    /// Set while this device applies a remote change (don't echo it back).
    applying_until: i64,
}

fn jam_local(app: &AppHandle) -> Arc<Mutex<JamLocal>> {
    if let Some(j) = app.try_state::<Arc<Mutex<JamLocal>>>() {
        return j.inner().clone();
    }
    let j: Arc<Mutex<JamLocal>> = Arc::default();
    app.manage(j.clone());
    app.state::<Arc<Mutex<JamLocal>>>().inner().clone()
}

fn now_ms() -> i64 {
    sonora_common::cache::unix_now() * 1000
}

/// Active Jams of friends (and this account's own).
pub async fn jams(app: &AppHandle) -> AppResult<Vec<JamView>> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let rows: Vec<JamRow> = cloud
        .select(
            "jam_sessions",
            "select=id,host_id,state,ended&ended=eq.false&order=id",
        )
        .await
        .map_err(cloud_err)?;
    let hosts: Vec<String> = rows.iter().map(|r| r.host_id.clone()).collect();
    let names = profiles(&cloud, &hosts).await?;
    let current = jam_local(app).lock().map(|j| j.id.clone()).unwrap_or(None);
    Ok(rows
        .into_iter()
        .filter(|r| !r.ended)
        .map(|r| {
            let state: JamState = serde_json::from_value(r.state).unwrap_or_default();
            JamView {
                host_name: names
                    .get(&r.host_id)
                    .map(|p| p.display_name.clone())
                    .unwrap_or_default(),
                mine: r.host_id == me,
                joined: current.as_deref() == Some(r.id.as_str()),
                host_id: r.host_id,
                id: r.id,
                track: state.track,
            }
        })
        .collect())
}

fn state_of(view: &PlayerStateView, me: &str) -> JamState {
    JamState {
        track: view.current.as_ref().map(|e| e.track.clone()),
        position_ms: view.position_ms as i64,
        playing: matches!(
            view.status,
            PlaybackState::Playing | PlaybackState::Buffering
        ),
        at: now_ms(),
        by: me.to_owned(),
    }
}

/// Starts a Jam hosted here; friends can join it.
pub async fn start_jam(app: &AppHandle) -> AppResult<String> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let view = app
        .try_state::<Arc<Player>>()
        .map(|p| p.state())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "player unavailable"))?;
    let state = serde_json::to_value(state_of(&view, &me))
        .map_err(|e| AppError::internal(e.to_string()))?;
    let id = sonora_library::playlists::new_id();
    cloud
        .insert(
            "jam_sessions",
            &json!({ "id": id, "host_id": me, "state": state }),
        )
        .await
        .map_err(cloud_err)?;
    enter(app, &id);
    Ok(id)
}

pub async fn join_jam(app: &AppHandle, jam_id: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    // A plain insert that returns nothing: an upsert asks for the row back,
    // and the members' read policy (only those already inside) refused it
    // ("new row violates row-level security policy"). Already inside (a
    // duplicate) is fine.
    match cloud
        .insert(
            "jam_members",
            &json!([{ "jam_id": jam_id, "user_id": me }]),
        )
        .await
    {
        Ok(()) => {}
        Err(sonora_cloud::CloudError::Api { status: 409, .. }) => {}
        Err(e) => return Err(cloud_err(e)),
    }
    enter(app, jam_id);
    Ok(())
}

pub async fn leave_jam(app: &AppHandle) -> AppResult<()> {
    let id = {
        let local = jam_local(app);
        let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
        let id = j.id.take();
        j.last_seen = None;
        id
    };
    let Some(id) = id else { return Ok(()) };
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    // The host ends it for everyone; a guest just leaves.
    let rows: Vec<JamRow> = cloud
        .select(
            "jam_sessions",
            &format!("select=id,host_id,state,ended&id={}", eq(&id)),
        )
        .await
        .map_err(cloud_err)?;
    if rows.first().is_some_and(|r| r.host_id == me) {
        cloud
            .update(
                "jam_sessions",
                &format!("id={}", eq(&id)),
                &json!({ "ended": true }),
            )
            .await
            .map_err(cloud_err)?;
    } else {
        cloud
            .delete(
                "jam_members",
                &format!("jam_id={}&user_id={}", eq(&id), eq(&me)),
            )
            .await
            .map_err(cloud_err)?;
    }
    Ok(())
}

fn enter(app: &AppHandle, id: &str) {
    let local = jam_local(app);
    {
        let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
        if j.id.as_deref() == Some(id) {
            return;
        }
        j.id = Some(id.to_owned());
        j.last_seen = None;
    }
    let app = app.clone();
    let id = id.to_owned();
    tauri::async_runtime::spawn(async move {
        while local
            .lock()
            .map(|j| j.id.as_deref() == Some(id.as_str()))
            .unwrap_or(false)
        {
            if let Err(e) = follow(&app, &id, &local).await {
                tracing::debug!("jam: {e}");
            }
            tokio::time::sleep(JAM_POLL).await;
        }
    });
}

/// One Jam step: apply others' changes here, publish local changes.
async fn follow(app: &AppHandle, id: &str, local: &Arc<Mutex<JamLocal>>) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let player = app
        .try_state::<Arc<Player>>()
        .map(|p| p.inner().clone())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "player unavailable"))?;
    let rows: Vec<JamRow> = cloud
        .select(
            "jam_sessions",
            &format!("select=id,host_id,state,ended&id={}", eq(id)),
        )
        .await
        .map_err(cloud_err)?;
    let Some(row) = rows.into_iter().next().filter(|r| !r.ended) else {
        // Ended (or no longer visible): leave.
        if let Ok(mut j) = local.lock() {
            j.id = None;
        }
        return Ok(());
    };
    let shared: JamState = serde_json::from_value(row.state).unwrap_or_default();
    let view = player.state();
    let here = state_of(&view, &me);
    let (seen, applying) = {
        let j = local.lock().unwrap_or_else(|p| p.into_inner());
        (j.last_seen.clone(), j.applying_until > now_ms())
    };
    let expected = if shared.playing {
        shared.position_ms + (now_ms() - shared.at).max(0)
    } else {
        shared.position_ms
    };
    let id_of = |s: &JamState| s.track.as_ref().map(|t| t.video_id.clone());
    let set_seen = |value: JamState, hold: bool| {
        let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
        j.last_seen = Some(value);
        if hold {
            j.applying_until = now_ms() + 3000;
        }
    };
    if seen.as_ref() != Some(&shared) && shared.by != me {
        // Someone else changed the Jam: follow it.
        if id_of(&here) != id_of(&shared) {
            if let Some(t) = shared.track.clone() {
                player.play(PlayContext::Tracks, vec![t], 0);
            }
        } else if (here.position_ms - expected).abs() > JAM_TOLERANCE_MS {
            player.seek(expected.max(0) as u64);
        }
        if shared.playing && !here.playing {
            player.resume();
        } else if !shared.playing && here.playing {
            player.pause();
        }
        set_seen(shared, true);
        return Ok(());
    }
    if applying {
        return Ok(());
    }
    let track_changed = id_of(&here) != id_of(&shared);
    let play_changed = here.playing != shared.playing;
    let drifted = (here.position_ms - expected).abs() > JAM_TOLERANCE_MS;
    if shared.by != me && !track_changed && !play_changed {
        // Someone else's timeline: correct the drift here instead of publishing.
        if drifted {
            player.seek(expected.max(0) as u64);
            set_seen(shared, true);
        }
        return Ok(());
    }
    // Publish a change made here (track, play/pause, or a seek by the last writer).
    if track_changed || play_changed || drifted {
        let value = serde_json::to_value(&here).map_err(|e| AppError::internal(e.to_string()))?;
        cloud
            .update(
                "jam_sessions",
                &format!("id={}", eq(id)),
                &json!({ "state": value }),
            )
            .await
            .map_err(cloud_err)?;
        set_seen(here, false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonora_common::TrackKind;

    fn t(id: &str) -> (String, Track) {
        (
            id.to_owned(),
            Track {
                video_id: id.to_owned(),
                title: id.to_owned(),
                artists: Vec::new(),
                album: None,
                duration_ms: None,
                thumbnail: None,
                explicit: false,
                kind: TrackKind::Song,
                year: None,
            },
        )
    }

    #[test]
    fn blend_puts_shared_favorites_first_then_alternates() {
        let mine = vec![t("a"), t("a"), t("a"), t("b"), t("b"), t("c")];
        let theirs = vec![t("x"), t("x"), t("c"), t("y")];
        let ids: Vec<String> = blend(&mine, &theirs, 10)
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        // c is in both; then a/x, b/c(seen), -/y in turn.
        assert_eq!(ids, ["c", "a", "x", "b", "y"]);
        assert_eq!(blend(&mine, &theirs, 2).len(), 2);
    }
}
