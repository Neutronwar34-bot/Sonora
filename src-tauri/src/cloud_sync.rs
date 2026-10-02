//! Sync between devices through the Sonora cloud (docs/specs/cloud.md):
//! likes, saved albums, followed artists and playlists are merged three
//! ways (as the base-platform mirror does) with the account's rows; plays
//! are uploaded for joint stats and Blend. Track ids are YouTube Music ids
//! on every device, so nothing needs matching.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonora_cloud::{Cloud, eq};
use sonora_common::{AlbumSummary, ArtistSummary, Track};
use sonora_library::{
    Database, app_state, cloud_store, collection, likes, mirror_store, playlists, tracks,
};
use sonora_sync::mirror::{merge_list, merge_set, merge_text};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::events::{LibraryChanged, LibraryScope};
use crate::state::AppState;

const EVERY: Duration = Duration::from_secs(5 * 60);
const DEBOUNCE: Duration = Duration::from_secs(15);
const PLAYS_BATCH: u32 = 500;
const PLAYS_SINCE: &str = "cloud.plays_since";

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SetState {
    items: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct ListState {
    cloud_id: String,
    items: Vec<String>,
    name: String,
    description: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ItemRow {
    item_id: String,
    data: Value,
    deleted: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudPlaylist {
    id: String,
    owner_id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    deleted: bool,
    /// Where it comes from (`supabase/07_origenes.sql`; absent before it).
    #[serde(default)]
    origins: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudItem {
    track_id: String,
    track: Value,
}

#[derive(Debug, Clone, Deserialize)]
struct Membership {
    playlist_id: String,
    role: String,
}

/// "YYYY-MM-DDTHH:MM:SSZ" for a Unix time (UTC).
pub fn iso8601(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

struct Ctx {
    app: AppHandle,
    db: Arc<Database>,
    cloud: Arc<Cloud>,
    me: String,
}

impl Ctx {
    fn state<T: for<'de> Deserialize<'de> + Default>(&self, kind: &str, key: &str) -> T {
        let (k, key) = (kind.to_owned(), key.to_owned());
        self.db
            .read(move |c| mirror_store::get(c, &k, &key))
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    async fn save_state<T: Serialize>(&self, kind: &str, key: &str, value: &T) -> Res<()> {
        let data = serde_json::to_string(value).map_err(err)?;
        let (k, key) = (kind.to_owned(), key.to_owned());
        self.db
            .write(move |c| mirror_store::set(c, &k, &key, &data))
            .await
            .map_err(err)
    }

    fn changed(&self, scope: LibraryScope, playlist_id: Option<String>) {
        let _ = (LibraryChanged { scope, playlist_id }).emit(&self.app);
    }
}

// ------------------------------------------------ likes, albums, artists

/// Where an item comes from (Sonora, YouTube Music, Spotify) travels inside
/// its JSON, so every device can split the library by origin (T5.24).
const ORIGINS_FIELD: &str = "_origins";

fn origins_of(v: &Value) -> Vec<String> {
    v.get(ORIGINS_FIELD)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|o| o.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Local items of a kind, keyed by id, with their JSON (origins included).
fn local_items(db: &Database, kind: &str) -> Res<HashMap<String, Value>> {
    let mut out = local_models(db, kind)?;
    let ids: Vec<String> = out.keys().cloned().collect();
    let k = kind.to_owned();
    let origins: HashMap<String, Vec<String>> = db
        .read(move |c| {
            let mut m = HashMap::new();
            for id in &ids {
                m.insert(id.clone(), sonora_library::origins::of(c, &k, id)?);
            }
            Ok(m)
        })
        .map_err(err)?;
    for (id, v) in &mut out {
        if let (Some(list), Value::Object(map)) = (origins.get(id), v) {
            map.insert(ORIGINS_FIELD.into(), json!(list));
        }
    }
    Ok(out)
}

fn local_models(db: &Database, kind: &str) -> Res<HashMap<String, Value>> {
    let mut out = HashMap::new();
    match kind {
        "like" => {
            let ids = db.read(likes::liked_ids).map_err(err)?;
            for id in ids {
                let i = id.clone();
                if let Some(t) = db.read(move |c| tracks::get(c, &i)).ok().flatten() {
                    out.insert(id, serde_json::to_value(t).map_err(err)?);
                }
            }
        }
        "album" => {
            for a in db.read(collection::saved_albums).map_err(err)? {
                out.insert(a.id.clone(), serde_json::to_value(&a).map_err(err)?);
            }
        }
        _ => {
            for a in db.read(collection::followed_artists).map_err(err)? {
                out.insert(a.id.clone(), serde_json::to_value(&a).map_err(err)?);
            }
        }
    }
    Ok(out)
}

/// Adds the origins the cloud knows to a local item (never removes any).
async fn add_origins(db: &Database, kind: &str, id: &str, list: Vec<String>) -> Res<()> {
    if list.is_empty() {
        return Ok(());
    }
    let (k, id) = (kind.to_owned(), id.to_owned());
    db.write(move |c| {
        for o in &list {
            sonora_library::origins::add(c, &k, &id, o)?;
        }
        Ok(())
    })
    .await
    .map_err(err)
}

async fn apply_local(db: &Database, kind: &str, data: Value, on: bool) -> Res<()> {
    // Added with its origins when the cloud knows them (a Spotify like stays
    // a Spotify like); removed from every origin.
    let origins = if on { origins_of(&data) } else { Vec::new() };
    match kind {
        "like" => {
            let t: Track = serde_json::from_value(data).map_err(err)?;
            db.write(move |c| {
                if origins.is_empty() {
                    likes::set_liked(c, &t, on)
                } else {
                    for o in &origins {
                        likes::set_liked_on(c, &t, o, true)?;
                    }
                    Ok(())
                }
            })
            .await
            .map_err(err)
        }
        "album" => {
            let a: AlbumSummary = serde_json::from_value(data).map_err(err)?;
            db.write(move |c| {
                if origins.is_empty() {
                    collection::set_album_saved(c, &a, None, on)
                } else {
                    for o in &origins {
                        collection::set_album_saved_on(c, &a, o, true)?;
                    }
                    Ok(())
                }
            })
            .await
            .map_err(err)
        }
        _ => {
            let a: ArtistSummary = serde_json::from_value(data).map_err(err)?;
            db.write(move |c| {
                if origins.is_empty() {
                    collection::set_artist_followed(c, &a, on)
                } else {
                    for o in &origins {
                        collection::set_artist_followed_on(c, &a, o, true)?;
                    }
                    Ok(())
                }
            })
            .await
            .map_err(err)
        }
    }
}

async fn sync_set(ctx: &Ctx, kind: &str) -> Res<()> {
    let rows: Vec<ItemRow> = ctx
        .cloud
        .select(
            "library_items",
            &format!("select=item_id,data,deleted&kind={}", eq(kind)),
        )
        .await
        .map_err(err)?;
    let remote: HashMap<String, Value> = rows
        .into_iter()
        .filter(|r| !r.deleted)
        .map(|r| (r.item_id, r.data))
        .collect();
    let local = local_items(&ctx.db, kind)?;
    let state_kind = format!("cloud_{kind}");
    let base: SetState = ctx.state(&state_kind, "");
    let local_keys: Vec<String> = local.keys().cloned().collect();
    let remote_keys: Vec<String> = remote.keys().cloned().collect();
    let m = merge_set(&base.items, &local_keys, &remote_keys);

    let rows: Vec<Value> = m
        .push_add
        .iter()
        .filter_map(|k| local.get(k).map(|d| (k, d, false)))
        .chain(
            m.push_remove
                .iter()
                .filter_map(|k| remote.get(k).map(|d| (k, d, true))),
        )
        .map(|(k, d, deleted)| {
            json!({ "user_id": ctx.me, "kind": kind, "item_id": k, "data": d, "deleted": deleted })
        })
        .collect();
    if !rows.is_empty() {
        ctx.cloud
            .upsert("library_items", &Value::Array(rows), "user_id,kind,item_id")
            .await
            .map_err(err)?;
    }
    let mut pulled = false;
    for k in &m.pull_add {
        if let Some(d) = remote.get(k) {
            apply_local(&ctx.db, kind, d.clone(), true).await?;
            pulled = true;
        }
    }
    // Items on both sides: origins are united (each side adds what it lacks).
    let mut grown = Vec::new();
    for k in m
        .merged
        .iter()
        .filter(|k| local.contains_key(*k) && remote.contains_key(*k))
    {
        let (l, r) = (origins_of(&local[k]), origins_of(&remote[k]));
        let missing_here: Vec<String> = r.iter().filter(|o| !l.contains(o)).cloned().collect();
        if !missing_here.is_empty() {
            add_origins(&ctx.db, kind, k, missing_here).await?;
            pulled = true;
        }
        if l.iter().any(|o| !r.contains(o)) {
            let mut d = local[k].clone();
            let mut all = r.clone();
            all.extend(l.into_iter().filter(|o| !r.contains(o)));
            if let Value::Object(map) = &mut d {
                map.insert(ORIGINS_FIELD.into(), json!(all));
            }
            grown.push(json!({ "user_id": ctx.me, "kind": kind, "item_id": k, "data": d, "deleted": false }));
        }
    }
    for chunk in grown.chunks(500) {
        ctx.cloud
            .upsert(
                "library_items",
                &Value::Array(chunk.to_vec()),
                "user_id,kind,item_id",
            )
            .await
            .map_err(err)?;
    }
    for k in &m.pull_remove {
        if let Some(d) = local.get(k) {
            apply_local(&ctx.db, kind, d.clone(), false).await?;
            pulled = true;
        }
    }
    if pulled {
        ctx.changed(
            match kind {
                "like" => LibraryScope::Likes,
                "album" => LibraryScope::Albums,
                _ => LibraryScope::Artists,
            },
            None,
        );
    }
    ctx.save_state(&state_kind, "", &SetState { items: m.merged })
        .await
}

// --------------------------------------------------------------- playlists

async fn write_items(ctx: &Ctx, cloud_id: &str, tracks: &[Track]) -> Res<()> {
    ctx.cloud
        .delete("playlist_items", &format!("playlist_id={}", eq(cloud_id)))
        .await
        .map_err(err)?;
    for (chunk_no, chunk) in tracks.chunks(500).enumerate() {
        let rows: Vec<Value> = chunk
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "playlist_id": cloud_id,
                    "position": (chunk_no * 500 + i + 1) as f64,
                    "track_id": t.video_id,
                    "track": t,
                    "added_by": ctx.me,
                })
            })
            .collect();
        ctx.cloud
            .insert("playlist_items", &Value::Array(rows))
            .await
            .map_err(err)?;
    }
    Ok(())
}

/// The project has the playlists' `origins` column (script 07).
static ORIGINS_COLUMN: AtomicBool = AtomicBool::new(false);

/// Unites a playlist's origins here and in the cloud (none is ever removed),
/// so the phone shows Spotify and YouTube Music playlists in their views.
async fn sync_origins(ctx: &Ctx, local_id: &str, remote: &CloudPlaylist, mine: bool) -> Res<()> {
    if !ORIGINS_COLUMN.load(Ordering::Relaxed) {
        return Ok(());
    }
    let l = local_id.to_owned();
    let local: Vec<String> = ctx
        .db
        .read(move |c| playlists::get(c, &l))
        .map_err(err)?
        .map(|p| p.origins)
        .unwrap_or_default()
        .into_iter()
        .filter(|o| o != sonora_library::origins::SONORA)
        .collect();
    let missing_here: Vec<String> = remote
        .origins
        .iter()
        .filter(|o| !local.contains(o) && o.as_str() != sonora_library::origins::SONORA)
        .cloned()
        .collect();
    if !missing_here.is_empty() {
        let l = local_id.to_owned();
        ctx.db
            .write(move |c| {
                for o in &missing_here {
                    sonora_library::origins::add(c, sonora_library::origins::PLAYLIST, &l, o)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        ctx.changed(LibraryScope::Playlists, None);
    }
    if mine && local.iter().any(|o| !remote.origins.contains(o)) {
        let mut all = remote.origins.clone();
        all.extend(local.into_iter().filter(|o| !remote.origins.contains(o)));
        ctx.cloud
            .update(
                "playlists",
                &format!("id={}", eq(&remote.id)),
                &json!({ "origins": all }),
            )
            .await
            .map_err(err)?;
    }
    Ok(())
}

async fn sync_playlist(
    ctx: &Ctx,
    local_id: &str,
    remote: &CloudPlaylist,
    writable: bool,
) -> Res<()> {
    let base: ListState = ctx.state("cloud_playlist", local_id);
    let base = if base.cloud_id == remote.id {
        base
    } else {
        ListState::default()
    };
    let items: Vec<CloudItem> = ctx
        .cloud
        .select(
            "playlist_items",
            &format!(
                "select=track_id,track&playlist_id={}&order=position",
                eq(&remote.id)
            ),
        )
        .await
        .map_err(err)?;
    let mut by_id: HashMap<String, Track> = HashMap::new();
    let mut remote_keys = Vec::new();
    for it in items {
        if let Ok(t) = serde_json::from_value::<Track>(it.track) {
            remote_keys.push(it.track_id.clone());
            by_id.insert(it.track_id, t);
        }
    }
    let l = local_id.to_owned();
    let local_tracks = ctx
        .db
        .read(move |c| playlists::all_tracks(c, &l))
        .map_err(err)?;
    let local_keys: Vec<String> = local_tracks.iter().map(|t| t.video_id.clone()).collect();
    for t in local_tracks {
        by_id.entry(t.video_id.clone()).or_insert(t);
    }
    let m = merge_list(&base.items, &local_keys, &remote_keys);
    let final_keys = if writable {
        m.merged.clone()
    } else {
        remote_keys.clone()
    };
    let ordered: Vec<Track> = final_keys
        .iter()
        .filter_map(|k| by_id.get(k).cloned())
        .collect();
    if writable && (!m.push_add.is_empty() || !m.push_remove.is_empty() || m.remote_reordered) {
        write_items(ctx, &remote.id, &ordered).await?;
    }
    if final_keys != local_keys {
        let (l, o) = (local_id.to_owned(), ordered.clone());
        ctx.db
            .write(move |c| playlists::set_items(c, &l, &o))
            .await
            .map_err(err)?;
        ctx.changed(LibraryScope::PlaylistItems, Some(local_id.to_owned()));
    }
    // Name and description.
    let l = local_id.to_owned();
    let info = ctx
        .db
        .read(move |c| playlists::get(c, &l))
        .map_err(err)?
        .ok_or("playlist vanished")?;
    let local_desc = info.description.clone().unwrap_or_default();
    let (bn, bd) = if base.cloud_id.is_empty() {
        (remote.name.clone(), remote.description.clone())
    } else {
        (base.name.clone(), base.description.clone())
    };
    let (name, description) = if writable {
        (
            merge_text(&bn, &info.name, &remote.name).to_owned(),
            merge_text(&bd, &local_desc, &remote.description).to_owned(),
        )
    } else {
        (remote.name.clone(), remote.description.clone())
    };
    if writable && (name != remote.name || description != remote.description) {
        ctx.cloud
            .update(
                "playlists",
                &format!("id={}", eq(&remote.id)),
                &json!({ "name": name, "description": description }),
            )
            .await
            .map_err(err)?;
    }
    if name != info.name || description != local_desc {
        let (l, n, d) = (local_id.to_owned(), name.clone(), description.clone());
        // Shared playlists of others are read-only locally but still renamed.
        ctx.db
            .write(move |c| {
                c.execute(
                    "UPDATE playlists SET name = ?2, description = ?3 WHERE id = ?1",
                    (&l, &n, Some(&d).filter(|d| !d.is_empty())),
                )?;
                Ok(())
            })
            .await
            .map_err(err)?;
        ctx.changed(LibraryScope::Playlists, Some(local_id.to_owned()));
    }
    ctx.save_state(
        "cloud_playlist",
        local_id,
        &ListState {
            cloud_id: remote.id.clone(),
            items: final_keys,
            name,
            description,
        },
    )
    .await
}

async fn sync_playlists(ctx: &Ctx) -> Res<()> {
    // With the origins column when the project has it (script 07).
    let rows: Vec<CloudPlaylist> = match ctx
        .cloud
        .select(
            "playlists",
            "select=id,owner_id,name,description,deleted,origins",
        )
        .await
    {
        Ok(rows) => {
            ORIGINS_COLUMN.store(true, Ordering::Relaxed);
            rows
        }
        Err(_) => {
            ORIGINS_COLUMN.store(false, Ordering::Relaxed);
            ctx.cloud
                .select("playlists", "select=id,owner_id,name,description,deleted")
                .await
                .map_err(err)?
        }
    };
    // Deleted on another device: delete the copy here too (only unlinking
    // it would upload it again as a new playlist).
    let deleted_mine: HashSet<String> = rows
        .iter()
        .filter(|p| p.deleted && p.owner_id == ctx.me)
        .map(|p| p.id.clone())
        .collect();
    let remote: Vec<CloudPlaylist> = rows.into_iter().filter(|p| !p.deleted).collect();
    let editor_of: HashSet<String> = ctx
        .cloud
        .select::<Membership>(
            "playlist_members",
            &format!("select=playlist_id,role&user_id={}", eq(&ctx.me)),
        )
        .await
        .map_err(err)?
        .into_iter()
        .filter(|m| m.role == "editor")
        .map(|m| m.playlist_id)
        .collect();
    let remote_by_id: HashMap<String, &CloudPlaylist> =
        remote.iter().map(|p| (p.id.clone(), p)).collect();
    let local = ctx.db.read(playlists::list).map_err(err)?;
    let local_ids: HashSet<String> = local.iter().map(|p| p.id.clone()).collect();
    let links = ctx.db.read(cloud_store::links).map_err(err)?;
    let states = ctx
        .db
        .read(|c| mirror_store::keys(c, "cloud_playlist"))
        .map_err(err)?;

    // Deleted here since the last sync: delete it in the cloud (owner only).
    for key in &states {
        if local_ids.contains(key) {
            continue;
        }
        let st: ListState = ctx.state("cloud_playlist", key);
        if remote_by_id
            .get(&st.cloud_id)
            .is_some_and(|p| p.owner_id == ctx.me)
        {
            ctx.cloud
                .update(
                    "playlists",
                    &format!("id={}", eq(&st.cloud_id)),
                    &json!({ "deleted": true }),
                )
                .await
                .map_err(err)?;
        }
        let k = key.clone();
        ctx.db
            .write(move |c| mirror_store::remove(c, "cloud_playlist", &k))
            .await
            .map_err(err)?;
    }
    // Gone from the cloud: deleted on another device (delete it here), or
    // no longer shared with this account (keep it, unlinked).
    for link in &links {
        if !remote_by_id.contains_key(&link.cloud_id) {
            let id = link.local_id.clone();
            let delete = link.owner.is_none() && deleted_mine.contains(&link.cloud_id);
            ctx.db
                .write(move |c| {
                    if delete {
                        playlists::delete(c, &id)?;
                    } else {
                        cloud_store::unlink(c, &id)?;
                    }
                    mirror_store::remove(c, "cloud_playlist", &id)
                })
                .await
                .map_err(err)?;
            ctx.changed(LibraryScope::Playlists, None);
        }
    }
    // Own cloud playlists (from another device) and ones shared with this
    // account as a member, linked to (or created as) local ones.
    let linked: HashMap<String, String> = links
        .iter()
        .map(|l| (l.cloud_id.clone(), l.local_id.clone()))
        .collect();
    for p in &remote {
        let mine = p.owner_id == ctx.me;
        let member = editor_of.contains(&p.id);
        let local_id = match linked.get(&p.id) {
            Some(l) => l.clone(),
            None if mine || member => {
                let (cid, name, desc) = (p.id.clone(), p.name.clone(), p.description.clone());
                let owner = (!mine).then(|| p.owner_id.clone());
                ctx.db
                    .write(move |c| {
                        let l = playlists::create(
                            c,
                            &name,
                            Some(&desc).filter(|d| !d.is_empty()).map(String::as_str),
                        )?;
                        cloud_store::link(c, &l, &cid, owner.as_deref(), None)?;
                        Ok(l)
                    })
                    .await
                    .map_err(err)?
            }
            // Shared with friends but not saved here: listed in the Friends view.
            None => continue,
        };
        if let Err(e) = sync_playlist(ctx, &local_id, p, mine || member).await {
            tracing::warn!(playlist = p.name, "cloud sync failed: {e}");
        }
        if let Err(e) = sync_origins(ctx, &local_id, p, mine).await {
            tracing::debug!(playlist = p.name, "playlist origins not synced: {e}");
        }
    }
    // Playlists made on this device: upload them.
    for p in &local {
        if p.system.is_some() || p.smart.is_some() || links.iter().any(|l| l.local_id == p.id) {
            continue;
        }
        let cid = sonora_library::playlists::new_id();
        let row = json!({
            "id": cid,
            "owner_id": ctx.me,
            "name": p.name,
            "description": p.description.clone().unwrap_or_default(),
        });
        ctx.cloud.insert("playlists", &row).await.map_err(err)?;
        let (l, c2) = (p.id.clone(), cid.clone());
        ctx.db
            .write(move |c| cloud_store::link(c, &l, &c2, None, None))
            .await
            .map_err(err)?;
        let remote = CloudPlaylist {
            id: cid,
            owner_id: ctx.me.clone(),
            name: p.name.clone(),
            description: p.description.clone().unwrap_or_default(),
            deleted: false,
            origins: Vec::new(),
        };
        if let Err(e) = sync_playlist(ctx, &p.id, &remote, true).await {
            tracing::warn!(playlist = p.name, "cloud upload failed: {e}");
        }
        if let Err(e) = sync_origins(ctx, &p.id, &remote, true).await {
            tracing::debug!(playlist = p.name, "playlist origins not synced: {e}");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------- plays

async fn upload_plays(ctx: &Ctx) -> Res<()> {
    loop {
        let since: i64 = ctx
            .db
            .read(|c| app_state::get(c, PLAYS_SINCE))
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let batch = ctx
            .db
            .read(move |c| cloud_store::plays_after(c, since, PLAYS_BATCH))
            .map_err(err)?;
        let Some(last) = batch.last().map(|p| p.played_at) else {
            return Ok(());
        };
        let rows: Vec<Value> = batch
            .iter()
            .map(|p| {
                json!({
                    "user_id": ctx.me,
                    "track_id": p.track.video_id,
                    "track": p.track,
                    "played_at": iso8601(p.played_at),
                    "played_ms": p.played_ms,
                })
            })
            .collect();
        ctx.cloud
            .upsert("plays", &Value::Array(rows), "user_id,track_id,played_at")
            .await
            .map_err(err)?;
        let value = last.to_string();
        ctx.db
            .write(move |c| app_state::set(c, PLAYS_SINCE, &value))
            .await
            .map_err(err)?;
        if batch.len() < PLAYS_BATCH as usize {
            return Ok(());
        }
    }
}

// ------------------------------------------------------------------ runner

static RUNNING: AtomicBool = AtomicBool::new(false);

/// One full sync. Does nothing when signed out.
pub async fn run_once(app: &AppHandle) -> Res<()> {
    let Ok(cloud) = crate::cloud_account::cloud(app) else {
        return Ok(());
    };
    let Some(me) = cloud.user_id() else {
        return Ok(());
    };
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = async {
        let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
        let ctx = Ctx {
            app: app.clone(),
            db,
            cloud,
            me,
        };
        let mut errors = Vec::new();
        for kind in ["like", "album", "artist"] {
            if let Err(e) = sync_set(&ctx, kind).await {
                errors.push(format!("{kind}: {e}"));
            }
        }
        if let Err(e) = sync_playlists(&ctx).await {
            errors.push(format!("playlists: {e}"));
        }
        if let Err(e) = upload_plays(&ctx).await {
            errors.push(format!("plays: {e}"));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
    .await;
    RUNNING.store(false, Ordering::SeqCst);
    if let Err(e) = &result {
        tracing::warn!("cloud sync: {e}");
    }
    result
}

/// Syncs every few minutes and shortly after library changes.
/// Day of the 0.2.0/0.2.1 bug that duplicated playlists (2026-09-29, UTC).
const DUPLICATES_FROM: i64 = 1_790_640_000;
const DUPLICATES_TO: i64 = 1_790_726_400;
const REPAIRED_KEY: &str = "repair.spotify_cloud_copies";

/// Once: deletes the local copies that bug made of Spotify playlists. The
/// next sync marks them deleted in the cloud, and the other devices
/// (the phone) delete their copies too.
async fn repair_spotify_copies(app: &AppHandle) -> Res<()> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    if db
        .read(|c| app_state::get(c, REPAIRED_KEY))
        .map_err(err)?
        .is_some()
    {
        return Ok(());
    }
    // Needs the account: the copies' cloud rows are deleted too, or the
    // next sync would bring them back.
    let Ok(cloud) = crate::cloud_account::cloud(app) else {
        return Ok(());
    };
    let Some(me) = cloud.user_id() else {
        return Ok(());
    };
    let copies: Vec<(String, String)> = db
        .read(|c| {
            let ids = cloud_store::spotify_cloud_copies(c, DUPLICATES_FROM, DUPLICATES_TO)?;
            let links = cloud_store::links(c)?;
            Ok(ids
                .into_iter()
                .filter_map(|id| {
                    links
                        .iter()
                        .find(|l| l.local_id == id && l.owner.is_none())
                        .map(|l| (id, l.cloud_id.clone()))
                })
                .collect())
        })
        .map_err(err)?;
    for (_, cloud_id) in &copies {
        cloud
            .update(
                "playlists",
                &format!("id={}&owner_id={}", eq(cloud_id), eq(&me)),
                &json!({ "deleted": true }),
            )
            .await
            .map_err(err)?;
    }
    let n = copies.len();
    db.write(move |c| {
        for (id, _) in &copies {
            playlists::delete(c, id)?;
            mirror_store::remove(c, "cloud_playlist", id)?;
        }
        app_state::set(c, REPAIRED_KEY, &n.to_string())
    })
    .await
    .map_err(err)?;
    if n > 0 {
        tracing::info!(
            removed = n,
            "duplicate playlists from the cloud bug removed"
        );
        let _ = LibraryChanged {
            scope: LibraryScope::Playlists,
            playlist_id: None,
        }
        .emit(app);
    }
    Ok(())
}

pub fn start(app: &AppHandle) {
    let kick = Arc::new(Notify::new());
    let k = kick.clone();
    LibraryChanged::listen(app, move |_| {
        if !RUNNING.load(Ordering::Relaxed) {
            k.notify_one();
        }
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            if let Err(e) = repair_spotify_copies(&app).await {
                tracing::warn!("duplicate playlists not repaired: {e}");
            }
            let _ = run_once(&app).await;
            tokio::select! {
                () = tokio::time::sleep(EVERY) => {}
                () = kick.notified() => tokio::time::sleep(DEBOUNCE).await,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates_are_utc() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_789_948_800), "2026-09-21T00:00:00Z");
        assert_eq!(iso8601(1_709_164_800 + 3661), "2024-02-29T01:01:01Z");
    }
}
