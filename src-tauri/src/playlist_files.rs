//! Playlist files (docs/specs/playlists-export.md): export one playlist or
//! all of them (ZIP) and import M3U/M3U8, XSPF, CSV or Sonora JSON. Entries
//! with a video id go in directly, file paths become local tracks, and
//! title/artist-only entries go through the matcher against YouTube Music.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sonora_common::cache::unix_now;
use sonora_common::{ArtistRef, Track, TrackKind};
use sonora_library::Database;
use sonora_library::local::{self, LocalFile};
use sonora_library::playlists::{self, PlaylistInfo};
use sonora_sync::formats::{self, ExportTrack, Format, ImportEntry};
use sonora_sync::matcher::{AUTO_MATCH, REVIEW};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

/// Title-only entries matched against YouTube Music at once.
const MATCH_PARALLEL: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    M3u8,
    Xspf,
    Csv,
    Json,
}

impl From<ExportFormat> for Format {
    fn from(f: ExportFormat) -> Self {
        match f {
            ExportFormat::M3u8 => Format::M3u8,
            ExportFormat::Xspf => Format::Xspf,
            ExportFormat::Csv => Format::Csv,
            ExportFormat::Json => Format::Json,
        }
    }
}

/// A doubtful match the user confirms (or not).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ReviewItem {
    /// What the file said ("Artist - Title").
    pub wanted: String,
    pub candidate: Track,
    pub score: f64,
}

#[derive(Debug, Clone, Default, Serialize, Type)]
pub struct ImportReport {
    pub playlist_id: String,
    pub name: String,
    /// Tracks added (direct, local and confident matches).
    pub added: u32,
    pub local: u32,
    pub matched: u32,
    pub review: Vec<ReviewItem>,
    /// Entries nothing was found for.
    pub unmatched: Vec<String>,
}

fn db_err(e: sonora_library::Error) -> String {
    e.to_string()
}

/// A safe file name from a playlist name.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "playlist".to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// The playlist's tracks, ready to be written.
fn export_tracks(db: &Database, id: &str) -> Result<(PlaylistInfo, Vec<ExportTrack>), String> {
    let id = id.to_owned();
    db.read(move |c| {
        let info = playlists::get(c, &id)?
            .ok_or_else(|| sonora_library::Error::Other(format!("playlist {id} not found")))?;
        let mut items = Vec::new();
        loop {
            let page = playlists::items_range(c, &id, items.len() as u32, 1000)?;
            let done = page.len() < 1000;
            items.extend(page);
            if done {
                break;
            }
        }
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let t = item.track;
            let path = sonora_library::tracks::local_file(c, &t.video_id)?;
            out.push(ExportTrack {
                video_id: t.video_id,
                title: t.title,
                artists: t.artists.into_iter().map(|a| a.name).collect(),
                album: t.album.map(|a| a.title),
                duration_ms: t.duration_ms,
                isrc: None,
                added_at: if item.added_at > 0 {
                    item.added_at
                } else {
                    info.created_at
                },
                path,
            });
        }
        Ok((info, out))
    })
    .map_err(db_err)
}

fn render(
    format: Format,
    info: &PlaylistInfo,
    tracks: &[ExportTrack],
    base: Option<&Path>,
) -> Result<Vec<u8>, String> {
    Ok(match format {
        Format::M3u8 => formats::to_m3u8(&info.name, tracks, base).into_bytes(),
        Format::Xspf => formats::to_xspf(&info.name, tracks).into_bytes(),
        Format::Csv => formats::to_csv(tracks).map_err(|e| e.to_string())?,
        Format::Json => {
            formats::to_json(&info.name, info.description.as_deref(), unix_now(), tracks)
                .map_err(|e| e.to_string())?
                .into_bytes()
        }
    })
}

/// Asks where to save and writes one playlist. `None`: cancelled.
pub async fn export_one(
    app: &AppHandle,
    id: &str,
    format: ExportFormat,
) -> Result<Option<String>, String> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let (info, tracks) = export_tracks(&db, id)?;
    let format = Format::from(format);
    let ext = format.extension();
    let app2 = app.clone();
    let file_name = format!("{}.{ext}", file_stem(&info.name));
    let target = tauri::async_runtime::spawn_blocking(move || {
        app2.dialog()
            .file()
            .set_file_name(file_name)
            .add_filter(ext.to_uppercase(), &[ext])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = target else {
        return Ok(None);
    };
    let bytes = render(format, &info, &tracks, path.parent())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Every playlist (generated ones included) in one ZIP. `None`: cancelled.
pub async fn export_all(app: &AppHandle, format: ExportFormat) -> Result<Option<String>, String> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let mut lists = db.read(playlists::list).map_err(db_err)?;
    lists.extend(db.read(playlists::list_system).map_err(db_err)?);
    let app2 = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        app2.dialog()
            .file()
            .set_file_name("Sonora playlists.zip")
            .add_filter("ZIP", &["zip"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = target else {
        return Ok(None);
    };
    let format = Format::from(format);
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut used = std::collections::HashSet::new();
    for info in lists {
        let (info, tracks) = export_tracks(&db, &info.id)?;
        let stem = file_stem(&info.name);
        let mut name = format!("{stem}.{}", format.extension());
        let mut n = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{stem} ({n}).{}", format.extension());
            n += 1;
        }
        // Inside a ZIP, file paths stay absolute (there's no common folder).
        let bytes = render(format, &info, &tracks, None)?;
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

fn wanted(e: &ImportEntry) -> String {
    match (e.artists.first(), &e.title) {
        (Some(a), Some(t)) => format!("{a} - {t}"),
        (None, Some(t)) => t.clone(),
        _ => e.video_id.clone().unwrap_or_default(),
    }
}

fn track_from_entry(video_id: String, e: &ImportEntry) -> Track {
    Track {
        title: e.title.clone().unwrap_or_else(|| video_id.clone()),
        video_id,
        artists: e
            .artists
            .iter()
            .map(|a| ArtistRef {
                id: None,
                name: a.clone(),
            })
            .collect(),
        album: None,
        duration_ms: e.duration_ms,
        thumbnail: None,
        explicit: false,
        kind: TrackKind::Song,
        year: None,
    }
}

/// A local file entry as a library track (read and linked now).
fn local_track(db: &Database, path: &Path) -> Option<Track> {
    let tags = sonora_downloads::scan::read_tags(path).ok()?;
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    let file = LocalFile {
        path: path.to_string_lossy().into_owned(),
        mtime,
        title: tags.title,
        artists: tags.artists,
        album: tags.album,
        album_artist: tags.album_artist,
        year: tags.year,
        duration_ms: tags.duration_ms,
        cover: None,
    };
    let id = local::track_id(&file.path);
    let f = file.clone();
    db.write_blocking(move |c| local::upsert_local(c, &[f]))
        .ok()?;
    let ids = vec![id];
    db.read(move |c| sonora_library::mixes::tracks_by_ids(c, &ids))
        .ok()?
        .into_iter()
        .next()
}

enum Resolved {
    Track(Track),
    Review(ReviewItem),
    Missing(String),
}

/// Title/artist-only entry → best YouTube Music song.
async fn match_entry(ytm: &sonora_ytm::Ytm, e: &ImportEntry) -> Resolved {
    let source = track_from_entry(String::new(), e);
    let query = wanted(e).replace(" - ", " ");
    let page = match ytm
        .search(&query, Some(sonora_ytm::SearchFilter::Songs), None)
        .await
    {
        Ok(p) => p,
        Err(_) => return Resolved::Missing(wanted(e)),
    };
    let candidates: Vec<Track> = page
        .items
        .into_iter()
        .filter_map(|i| match i {
            sonora_common::ShelfItem::Track(t) => Some(t),
            _ => None,
        })
        .collect();
    match sonora_sync::matcher::best_match(&source, &candidates, REVIEW) {
        Some((t, s)) if s >= AUTO_MATCH => Resolved::Track(t.clone()),
        Some((t, s)) => Resolved::Review(ReviewItem {
            wanted: wanted(e),
            candidate: t.clone(),
            score: s,
        }),
        None => Resolved::Missing(wanted(e)),
    }
}

/// Asks for a file and imports it as a new playlist. `None`: cancelled.
pub async fn import(app: &AppHandle) -> Result<Option<ImportReport>, String> {
    let app2 = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app2.dialog()
            .file()
            .add_filter("Playlist", &["m3u", "m3u8", "xspf", "csv", "json"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    import_file(app, &path).await.map(Some)
}

pub async fn import_file(app: &AppHandle, path: &Path) -> Result<ImportReport, String> {
    let format = Format::from_path(path).ok_or("unsupported playlist file")?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let parsed = formats::parse(&bytes, format, path.parent()).map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let db = state.db().await.map_err(|e| e.message)?;
    let offline = state.settings.lock().is_ok_and(|s| s.storage.offline_mode);
    let ytm = state.ytm.clone().filter(|_| !offline);

    let mut report = ImportReport {
        name: parsed
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                path.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Playlist".into())
            }),
        ..ImportReport::default()
    };
    // Slots keep the file's order; title-only entries are filled after matching.
    let mut slots: Vec<Option<Track>> = vec![None; parsed.entries.len()];
    let mut to_match: Vec<usize> = Vec::new();
    for (i, e) in parsed.entries.iter().enumerate() {
        if let Some(id) = &e.video_id {
            slots[i] = Some(track_from_entry(id.clone(), e));
        } else if let Some(p) = e.path.as_deref().map(PathBuf::from).filter(|p| p.is_file()) {
            let db = db.clone();
            match tauri::async_runtime::spawn_blocking(move || local_track(&db, &p))
                .await
                .ok()
                .flatten()
            {
                Some(t) => {
                    report.local += 1;
                    slots[i] = Some(t);
                }
                None => report.unmatched.push(wanted(e)),
            }
        } else if e.title.is_some() {
            to_match.push(i);
        } else {
            report.unmatched.push(wanted(e));
        }
    }
    if let Some(ytm) = &ytm {
        for chunk in to_match.chunks(MATCH_PARALLEL) {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&i| {
                    let (ytm, e) = (ytm.clone(), parsed.entries[i].clone());
                    tauri::async_runtime::spawn(async move { (i, match_entry(&ytm, &e).await) })
                })
                .collect();
            for h in handles {
                let Ok((i, r)) = h.await else { continue };
                match r {
                    Resolved::Track(t) => {
                        report.matched += 1;
                        slots[i] = Some(t);
                    }
                    Resolved::Review(item) => report.review.push(item),
                    Resolved::Missing(w) => report.unmatched.push(w),
                }
            }
        }
    } else {
        report
            .unmatched
            .extend(to_match.iter().map(|&i| wanted(&parsed.entries[i])));
    }

    let tracks: Vec<Track> = slots.into_iter().flatten().collect();
    report.added = tracks.len() as u32;
    let (name, description) = (report.name.clone(), parsed.description.clone());
    report.playlist_id = db
        .write(move |c| {
            let id = playlists::create(c, &name, description.as_deref())?;
            if !tracks.is_empty() {
                playlists::add_items(c, &id, &tracks, None)?;
            }
            Ok(id)
        })
        .await
        .map_err(db_err)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_stem("Rock: 70s / 80s?"), "Rock_ 70s _ 80s_");
        assert_eq!(file_stem("  ...  "), "playlist");
        assert_eq!(file_stem("Café"), "Café");
    }
}
