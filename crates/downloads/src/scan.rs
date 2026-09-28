//! Reading the user's music folders: audio files and their tags (`lofty`).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};

use crate::Result;

/// Extensions the player can decode.
pub const AUDIO_EXTENSIONS: [&str; 9] = [
    "mp3", "m4a", "mp4", "aac", "flac", "ogg", "oga", "opus", "wav",
];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn mtime(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Audio files under `root` (recursively) with their modification time.
/// Hidden folders and Sonora's partial downloads are skipped.
pub fn walk(root: &Path) -> Vec<(PathBuf, i64)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let hidden = name.to_string_lossy().starts_with('.');
            match entry.file_type() {
                Ok(t) if t.is_dir() && !hidden => stack.push(path),
                Ok(t) if t.is_file() && !hidden && is_audio(&path) => {
                    let m = mtime(&path);
                    out.push((path, m));
                }
                _ => {}
            }
        }
    }
    out.sort();
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileTags {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<u16>,
    pub duration_ms: Option<u64>,
    /// Front cover (or the first picture) bytes.
    pub picture: Option<Vec<u8>>,
}

/// Splits "A; B", "A / B" and "A feat. B" into artists. Commas and "&"
/// stay: they are part of names like "Earth, Wind & Fire".
pub fn split_artists(text: &str) -> Vec<String> {
    let mut parts = vec![text.to_owned()];
    for sep in [";", " / ", " feat. ", " ft. "] {
        parts = parts
            .iter()
            .flat_map(|p| p.split(sep).map(str::to_owned).collect::<Vec<_>>())
            .collect();
    }
    let mut out: Vec<String> = Vec::new();
    for p in parts.into_iter().map(|p| p.trim().to_owned()) {
        if !p.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
            out.push(p);
        }
    }
    out
}

/// Tags of one file; the title falls back to the file name.
pub fn read_tags(path: &Path) -> Result<FileTags> {
    let file = Probe::open(path)?.guess_file_type()?.read()?;
    let duration = file.properties().duration();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(tag) = tag else {
        return Ok(FileTags {
            title: stem,
            duration_ms: Some(duration.as_millis() as u64).filter(|d| *d > 0),
            ..FileTags::default()
        });
    };
    let text = |k: ItemKey| tag.get_string(&k).map(str::to_owned);
    let artists = tag.artist().map(|a| split_artists(&a)).unwrap_or_default();
    let year = tag.year().map(|y| y as u16).or_else(|| {
        text(ItemKey::RecordingDate).and_then(|d| d.get(..4).and_then(|y| y.parse().ok()))
    });
    let picture = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())
        .map(|p| p.data().to_vec());
    Ok(FileTags {
        title: tag
            .title()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or(stem),
        artists,
        album: tag
            .album()
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty()),
        album_artist: text(ItemKey::AlbumArtist).filter(|a| !a.trim().is_empty()),
        year,
        duration_ms: Some(duration.as_millis() as u64).filter(|d| *d > 0),
        picture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tag::{ExtraTags, TagInfo, write_extra_tags, write_tags};

    fn wav(path: &Path) {
        // 0.1 s of silence, 8 kHz mono 16-bit.
        let samples = 800u32;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&16000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(samples * 2).to_le_bytes());
        v.resize(v.len() + samples as usize * 2, 0);
        std::fs::write(path, v).unwrap();
    }

    #[test]
    fn walks_audio_files_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::create_dir_all(dir.path().join(".sonora-partial")).unwrap();
        for f in [
            "a/1.MP3",
            "a/b/2.flac",
            "notes.txt",
            ".sonora-partial/x.m4a",
        ] {
            std::fs::write(dir.path().join(f), b"x").unwrap();
        }
        let found: Vec<String> = walk(dir.path())
            .into_iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(found, ["1.MP3", "2.flac"]);
    }

    #[test]
    fn artists_are_split_and_deduped() {
        assert_eq!(split_artists("A; B"), ["A", "B"]);
        assert_eq!(split_artists("A feat. B"), ["A", "B"]);
        assert_eq!(split_artists("Earth, Wind & Fire"), ["Earth, Wind & Fire"]);
        assert_eq!(split_artists("AC/DC"), ["AC/DC"]);
        assert_eq!(split_artists("A; a"), ["A"]);
    }

    #[test]
    fn reads_written_tags_and_falls_back_to_the_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("Mi canción.wav");
        wav(&bare);
        let t = read_tags(&bare).unwrap();
        assert_eq!(t.title, "Mi canción");
        assert_eq!(t.duration_ms, Some(100));

        let tagged = dir.path().join("t.wav");
        wav(&tagged);
        write_tags(
            &tagged,
            &TagInfo {
                title: "Song".into(),
                artists: vec!["A".into()],
                album: Some("Album".into()),
                year: Some(2001),
                ..TagInfo::default()
            },
        )
        .unwrap();
        let t = read_tags(&tagged).unwrap();
        assert_eq!(t.title, "Song");
        assert_eq!(t.artists, ["A"]);
        assert_eq!(t.album.as_deref(), Some("Album"));
        assert_eq!(t.year, Some(2001));
    }

    #[test]
    fn extra_tags_are_added_without_touching_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("e.wav");
        wav(&path);
        write_tags(
            &path,
            &TagInfo {
                title: "Song".into(),
                artists: vec!["A".into()],
                ..TagInfo::default()
            },
        )
        .unwrap();
        write_extra_tags(
            &path,
            &ExtraTags {
                isrc: Some("GBUM71029604".into()),
                track_no: Some(11),
                disc_no: Some(1),
                date: Some("1975-11-21".into()),
                label: Some("EMI".into()),
                recording_id: Some("rec-1".into()),
                release_id: None,
            },
        )
        .unwrap();
        let t = read_tags(&path).unwrap();
        assert_eq!(t.title, "Song");
        assert_eq!(t.artists, ["A"]);
        assert_eq!(t.year, Some(1975));
        let file = lofty::read_from_path(&path).unwrap();
        let tag = file.primary_tag().unwrap();
        assert_eq!(
            tag.get_string(&lofty::tag::ItemKey::Isrc),
            Some("GBUM71029604")
        );
        assert_eq!(tag.get_string(&lofty::tag::ItemKey::Label), Some("EMI"));
        assert_eq!(lofty::tag::Accessor::track(tag), Some(11));
        assert_eq!(lofty::tag::Accessor::disk(tag), Some(1));
    }
}
