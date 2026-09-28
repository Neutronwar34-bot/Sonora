//! Tags for downloaded files (title, artists, album artist, album, track
//! number, year, front cover and lyrics) written with `lofty`.

use std::path::Path;

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};

use crate::Result;

#[derive(Debug, Clone, Default)]
pub struct TagInfo {
    pub title: String,
    pub artists: Vec<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub track_no: Option<u32>,
    pub year: Option<u16>,
    /// Cover image bytes (JPEG or PNG; WebP is converted to JPEG).
    pub cover: Option<Vec<u8>>,
}

/// JPEG or PNG bytes for embedding; other formats are re-encoded as JPEG.
fn embeddable(bytes: Vec<u8>) -> Result<(Vec<u8>, MimeType)> {
    match bytes.as_slice() {
        [0xFF, 0xD8, 0xFF, ..] => Ok((bytes, MimeType::Jpeg)),
        [0x89, b'P', b'N', b'G', ..] => Ok((bytes, MimeType::Png)),
        _ => {
            let img = image::load_from_memory(&bytes)?.to_rgb8();
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Jpeg)?;
            Ok((out.into_inner(), MimeType::Jpeg))
        }
    }
}

/// Embeds unsynced lyrics (replacing earlier ones).
pub fn write_lyrics(path: &Path, text: &str) -> Result<()> {
    let mut file = Probe::open(path)?.guess_file_type()?.read()?;
    let tag_type = file.primary_tag_type();
    if file.tag(tag_type).is_none() {
        file.insert_tag(Tag::new(tag_type));
    }
    if let Some(tag) = file.tag_mut(tag_type) {
        tag.insert_text(ItemKey::Lyrics, text.to_owned());
    }
    file.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

/// Writes `info` into the file at `path`, replacing previous values.
pub fn write_tags(path: &Path, info: &TagInfo) -> Result<()> {
    let mut file = Probe::open(path)?.guess_file_type()?.read()?;
    let tag_type = file.primary_tag_type();
    if file.tag(tag_type).is_none() {
        file.insert_tag(Tag::new(tag_type));
    }
    let Some(tag) = file.tag_mut(tag_type) else {
        return Ok(());
    };
    tag.set_title(info.title.clone());
    if !info.artists.is_empty() {
        tag.set_artist(info.artists.join(", "));
    }
    if let Some(a) = &info.album {
        tag.set_album(a.clone());
    }
    if let Some(a) = info.album_artist.as_ref().or(info.artists.first()) {
        tag.insert_text(ItemKey::AlbumArtist, a.clone());
    }
    if let Some(n) = info.track_no {
        tag.set_track(n);
    }
    if let Some(y) = info.year {
        tag.insert_text(ItemKey::Year, y.to_string());
        tag.insert_text(ItemKey::RecordingDate, y.to_string());
    }
    if let Some(bytes) = info.cover.clone() {
        let (data, mime) = embeddable(bytes)?;
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(Picture::new_unchecked(
            PictureType::CoverFront,
            Some(mime),
            None,
            data,
        ));
    }
    file.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

/// Details found by AcoustID/MusicBrainz. Only the fields present are
/// written; title, artists and album stay as they are.
#[derive(Debug, Clone, Default)]
pub struct ExtraTags {
    pub isrc: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    /// "YYYY", "YYYY-MM" or "YYYY-MM-DD".
    pub date: Option<String>,
    pub label: Option<String>,
    pub recording_id: Option<String>,
    pub release_id: Option<String>,
}

/// Adds `extra` to the tags of the file at `path`.
pub fn write_extra_tags(path: &Path, extra: &ExtraTags) -> Result<()> {
    let mut file = Probe::open(path)?.guess_file_type()?.read()?;
    let tag_type = file.primary_tag_type();
    if file.tag(tag_type).is_none() {
        file.insert_tag(Tag::new(tag_type));
    }
    let Some(tag) = file.tag_mut(tag_type) else {
        return Ok(());
    };
    let texts = [
        (ItemKey::Isrc, &extra.isrc),
        (ItemKey::Label, &extra.label),
        (ItemKey::RecordingDate, &extra.date),
        (ItemKey::MusicBrainzRecordingId, &extra.recording_id),
        (ItemKey::MusicBrainzReleaseId, &extra.release_id),
    ];
    for (key, value) in texts {
        if let Some(v) = value {
            tag.insert_text(key, v.clone());
        }
    }
    if let Some(year) = extra.date.as_deref().and_then(|d| d.get(..4)) {
        tag.insert_text(ItemKey::Year, year.to_owned());
    }
    if let Some(n) = extra.track_no {
        tag.set_track(n);
    }
    if let Some(n) = extra.disc_no {
        tag.set_disk(n);
    }
    file.save_to_path(path, WriteOptions::default())?;
    Ok(())
}
