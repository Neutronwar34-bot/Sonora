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
use sonora_library::{app_state, cloud_store, playlists};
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

/// The Jam this device is in (app_state): it goes on after a restart.
const JAM_KEY: &str = "jam.current";
/// Songs of the shared queue (what comes next, for everyone).
const JAM_QUEUE: usize = 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct JamState {
    track: Option<Track>,
    /// The next songs, in play order: everyone's queue.
    queue: Vec<Track>,
    position_ms: i64,
    playing: bool,
    /// Unix ms (the writer's clock) when this state was written.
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

/// The cheap poll: has the shared state changed since it was last read?
#[derive(Debug, Deserialize)]
struct JamHead {
    ended: bool,
    #[serde(default)]
    updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JamStateRow {
    state: Value,
    #[serde(default)]
    updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JamMemberRow {
    #[serde(default)]
    joined_at: Option<String>,
}

#[derive(Default)]
struct JamLocal {
    id: Option<String>,
    last_seen: Option<JamState>,
    /// Set while this device applies a remote change (don't echo it back).
    applying_until: i64,
    /// The last shared state read, with its `updated_at` (server time) and
    /// that time in Unix ms: an unchanged row isn't downloaded again.
    shared: Option<(Option<String>, Option<i64>, JamState)>,
    /// Server clock minus this device's clock (ms), once measured: phones and
    /// computers disagree by seconds, enough to put everyone out of sync.
    skew_ms: Option<i64>,
    /// Player seeks already accounted for (more: the listener seeked here).
    seeks_known: u64,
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
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Unix ms of a Postgres timestamp ("2026-10-16T12:34:56.123456+00:00").
fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    let mut ms = 0;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        let digits: String = s[start..i]
            .chars()
            .chain(std::iter::repeat('0'))
            .take(3)
            .collect();
        ms = digits.parse::<i64>().ok()?;
    }
    let offset = match b.get(i) {
        None | Some(b'Z' | b'z') => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let oh = num(i + 1..i + 3)?;
            let om = if b.get(i + 3) == Some(&b':') {
                num(i + 4..i + 6)
            } else {
                num(i + 3..i + 5)
            }
            .unwrap_or(0);
            let o = (oh * 60 + om) * 60_000;
            if sign == b'-' { -o } else { o }
        }
        _ => return None,
    };
    // Days since 1970 of the civil date (Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((mo + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + se * 1000 + ms - offset)
}

/// Remembers (or forgets) the Jam this device is in.
async fn remember(app: &AppHandle, id: Option<String>) {
    let Ok(db) = app.state::<AppState>().db().await else {
        return;
    };
    let value = id.unwrap_or_default();
    if let Err(e) = db.write(move |c| app_state::set(c, JAM_KEY, &value)).await {
        tracing::debug!("jam not remembered: {e}");
    }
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

/// What comes next here, in play order (the queue a Jam shares).
fn upcoming(player: &Player) -> Vec<Track> {
    let q = player.queue_page(0, JAM_QUEUE);
    q.next_up
        .into_iter()
        .chain(q.next_from_context)
        .take(JAM_QUEUE)
        .map(|e| e.track)
        .collect()
}

fn state_of(view: &PlayerStateView, queue: Vec<Track>, me: &str) -> JamState {
    JamState {
        track: view.current.as_ref().map(|e| e.track.clone()),
        queue,
        position_ms: view.position_ms as i64,
        // A song that is still loading counts as playing: it's about to.
        playing: matches!(
            view.status,
            PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading
        ),
        at: now_ms(),
        by: me.to_owned(),
    }
}

/// Where the shared song is now. Someone else's change is timed with the
/// server's clock (`updated_at`), not theirs.
fn expected_position(
    shared: &JamState,
    updated_ms: Option<i64>,
    skew_ms: Option<i64>,
    me: &str,
) -> i64 {
    if !shared.playing {
        return shared.position_ms;
    }
    let elapsed = match (updated_ms, skew_ms) {
        (Some(updated), Some(skew)) if shared.by != me => now_ms() + skew - updated,
        _ => now_ms() - shared.at,
    };
    shared.position_ms + elapsed.max(0)
}

/// Starts a Jam hosted here; friends can join it.
pub async fn start_jam(app: &AppHandle) -> AppResult<String> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let player = app
        .try_state::<Arc<Player>>()
        .map(|p| p.inner().clone())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "player unavailable"))?;
    let state = serde_json::to_value(state_of(&player.state(), upcoming(&player), &me))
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
    let sent = now_ms();
    let fresh = match cloud
        .insert("jam_members", &json!([{ "jam_id": jam_id, "user_id": me }]))
        .await
    {
        Ok(()) => true,
        Err(sonora_cloud::CloudError::Api { status: 409, .. }) => false,
        Err(e) => return Err(cloud_err(e)),
    };
    let back = now_ms();
    enter(app, jam_id);
    if fresh {
        // `joined_at` is the server's time of that insert: it tells how far
        // this device's clock is from the server's.
        let rows: Vec<JamMemberRow> = cloud
            .select(
                "jam_members",
                &format!("select=joined_at&jam_id={}&user_id={}", eq(jam_id), eq(&me)),
            )
            .await
            .unwrap_or_default();
        if let Some(server) = rows
            .first()
            .and_then(|r| r.joined_at.as_deref())
            .and_then(parse_ts)
        {
            let local = jam_local(app);
            let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
            j.skew_ms = Some(server - (sent + back) / 2);
        }
    }
    Ok(())
}

pub async fn leave_jam(app: &AppHandle) -> AppResult<()> {
    let id = {
        let local = jam_local(app);
        let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
        let id = j.id.take();
        j.last_seen = None;
        j.shared = None;
        id
    };
    let Some(id) = id else { return Ok(()) };
    remember(app, None).await;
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

/// After a restart, goes back into the Jam this device was in (or the one
/// hosted by this account): closing the app didn't leave it, so without
/// this the others kept hearing a Jam nobody was updating.
pub fn resume_jam(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The account signs in a moment after start.
        for _ in 0..60 {
            if cloud(&app).ok().and_then(|c| c.user_id()).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        if let Err(e) = resume(&app).await {
            tracing::debug!("jam not resumed: {e}");
        }
    });
}

async fn resume(app: &AppHandle) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = me(&cloud)?;
    let db = app.state::<AppState>().db().await?;
    let saved = db
        .read(|c| app_state::get(c, JAM_KEY))?
        .filter(|s| !s.is_empty());
    let rows: Vec<JamRow> = cloud
        .select(
            "jam_sessions",
            "select=id,host_id,state,ended&ended=eq.false&order=updated_at.desc",
        )
        .await
        .map_err(cloud_err)?;
    let pick = rows
        .iter()
        .find(|r| saved.as_deref() == Some(r.id.as_str()))
        .or_else(|| rows.iter().find(|r| r.host_id == me));
    let Some(row) = pick else {
        if saved.is_some() {
            remember(app, None).await;
        }
        return Ok(());
    };
    if row.host_id != me {
        // A guest who left from another device isn't inside any more.
        let inside: Vec<JamMemberRow> = cloud
            .select(
                "jam_members",
                &format!(
                    "select=joined_at&jam_id={}&user_id={}",
                    eq(&row.id),
                    eq(&me)
                ),
            )
            .await
            .map_err(cloud_err)?;
        if inside.is_empty() {
            remember(app, None).await;
            return Ok(());
        }
    }
    enter(app, &row.id);
    Ok(())
}

fn enter(app: &AppHandle, id: &str) {
    let local = jam_local(app);
    {
        let mut j = local.lock().unwrap_or_else(|p| p.into_inner());
        if j.id.as_deref() == Some(id) {
            return;
        }
        *j = JamLocal {
            id: Some(id.to_owned()),
            ..JamLocal::default()
        };
        if let Some(p) = app.try_state::<Arc<Player>>() {
            j.seeks_known = p.seek_count();
        }
    }
    let app = app.clone();
    let id = id.to_owned();
    tauri::async_runtime::spawn(async move {
        remember(&app, Some(id.clone())).await;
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
    let lock = || local.lock().unwrap_or_else(|p| p.into_inner());
    let heads: Vec<JamHead> = cloud
        .select(
            "jam_sessions",
            &format!("select=ended,updated_at&id={}", eq(id)),
        )
        .await
        .map_err(cloud_err)?;
    let Some(head) = heads.into_iter().next().filter(|h| !h.ended) else {
        // Ended (or no longer visible): leave.
        let left = {
            let mut j = lock();
            let here = j.id.as_deref() == Some(id);
            if here {
                j.id = None;
            }
            here
        };
        if left {
            remember(app, None).await;
        }
        return Ok(());
    };
    let cached = lock()
        .shared
        .clone()
        .filter(|(at, _, _)| *at == head.updated_at);
    let (updated_ms, shared) = match cached {
        Some((_, ms, s)) => (ms, s),
        None => {
            let rows: Vec<JamStateRow> = cloud
                .select(
                    "jam_sessions",
                    &format!("select=state,updated_at&id={}", eq(id)),
                )
                .await
                .map_err(cloud_err)?;
            let Some(row) = rows.into_iter().next() else {
                return Ok(());
            };
            let s: JamState = serde_json::from_value(row.state).unwrap_or_default();
            let ms = row.updated_at.as_deref().and_then(parse_ts);
            let mut j = lock();
            if s.by == me
                && let Some(server) = ms
            {
                // Written here at `at` (this clock), stored at `server`.
                j.skew_ms = Some(server - s.at);
            }
            j.shared = Some((row.updated_at, ms, s.clone()));
            (ms, s)
        }
    };
    let view = player.state();
    let here = state_of(&view, upcoming(&player), &me);
    let loading = view.status == PlaybackState::Loading;
    let (seen, applying, skew, seeks_known) = {
        let j = lock();
        (
            j.last_seen.clone(),
            j.applying_until > now_ms(),
            j.skew_ms,
            j.seeks_known,
        )
    };
    let seeks = player.seek_count();
    let user_seeked = seeks != seeks_known;
    let expected = expected_position(&shared, updated_ms, skew, &me);
    let id_of = |s: &JamState| s.track.as_ref().map(|t| t.video_id.clone());
    let ids = |q: &[Track]| q.iter().map(|t| t.video_id.clone()).collect::<Vec<_>>();
    // Never past the end: a stale state would skip the song.
    let duration = shared
        .track
        .as_ref()
        .and_then(|t| t.duration_ms)
        .map_or(view.duration_ms as i64, |d| d as i64);
    let target = |ms: i64| {
        let ms = if duration > 1000 {
            ms.min(duration - 1000)
        } else {
            ms
        };
        ms.max(0) as u64
    };
    let mark = |value: Option<JamState>, hold: bool| {
        let mut j = lock();
        if value.is_some() {
            j.last_seen = value;
        }
        if hold {
            j.applying_until = now_ms() + 3000;
        }
        j.seeks_known = player.seek_count();
    };
    if seen.as_ref() != Some(&shared) && shared.by != me {
        // Someone else changed the Jam: follow it, from where it goes.
        if id_of(&here) != id_of(&shared) {
            match shared.track.clone() {
                Some(t) => {
                    let mut list = vec![t];
                    list.extend(shared.queue.iter().cloned());
                    player.play_from(
                        PlayContext::Tracks,
                        list,
                        0,
                        target(expected),
                        shared.playing,
                    );
                    // In the shared order even when shuffle is on here.
                    let queue = shared.queue.clone();
                    player.edit_queue(move |q| q.replace_upcoming(queue));
                }
                None if here.playing => player.pause(),
                None => {}
            }
        } else {
            if ids(&here.queue) != ids(&shared.queue) {
                let queue = shared.queue.clone();
                player.edit_queue(move |q| q.replace_upcoming(queue));
            }
            if (here.position_ms - expected).abs() > JAM_TOLERANCE_MS {
                player.seek(target(expected));
            }
            if shared.playing && !here.playing {
                player.resume();
            } else if !shared.playing && here.playing {
                player.pause();
            }
        }
        mark(Some(shared), true);
        return Ok(());
    }
    if applying {
        mark(None, false);
        return Ok(());
    }
    let track_changed = id_of(&here) != id_of(&shared);
    // While a song loads, its play state isn't settled yet.
    let play_changed = here.playing != shared.playing && !loading;
    let queue_changed = ids(&here.queue) != ids(&shared.queue);
    let drifted = !loading && (here.position_ms - expected).abs() > JAM_TOLERANCE_MS;
    if shared.by != me && !track_changed && !play_changed && !queue_changed && !user_seeked {
        // Someone else's timeline: correct the drift here instead of publishing.
        if drifted {
            player.seek(target(expected));
            mark(Some(shared), true);
        }
        return Ok(());
    }
    // Publish a change made here: song, play/pause, queue or a seek.
    if track_changed || play_changed || queue_changed || drifted || user_seeked {
        let value = serde_json::to_value(&here).map_err(|e| AppError::internal(e.to_string()))?;
        cloud
            .update(
                "jam_sessions",
                &format!("id={}", eq(id)),
                &json!({ "state": value }),
            )
            .await
            .map_err(cloud_err)?;
        let mut j = lock();
        j.last_seen = Some(here);
        j.shared = None;
        j.seeks_known = seeks;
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

    #[test]
    fn reads_postgres_timestamps() {
        assert_eq!(parse_ts("1970-01-01T00:00:00+00:00"), Some(0));
        assert_eq!(parse_ts("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(
            parse_ts("2026-10-16T12:34:56.123456+00:00"),
            Some(1_792_154_096_123)
        );
        assert_eq!(
            parse_ts("2026-10-16T07:34:56.123-05:00"),
            parse_ts("2026-10-16T12:34:56.123+00")
        );
        assert_eq!(parse_ts("ayer"), None);
    }

    #[test]
    fn the_shared_song_moves_on_by_the_server_clock() {
        let state = JamState {
            position_ms: 10_000,
            playing: true,
            at: now_ms() - 60_000, // a writer whose clock is a minute behind
            by: "them".into(),
            ..JamState::default()
        };
        // Written 2 s ago by the server's clock; this clock agrees with it.
        let pos = expected_position(&state, Some(now_ms() - 2000), Some(0), "me");
        assert!((11_900..=12_500).contains(&pos), "{pos}");
        let paused = JamState {
            playing: false,
            ..state
        };
        assert_eq!(expected_position(&paused, None, None, "me"), 10_000);
    }
}
