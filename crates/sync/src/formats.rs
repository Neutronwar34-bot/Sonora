//! Playlist files (docs/specs/playlists-export.md): M3U8, XSPF, CSV and the
//! lossless `sonora.playlist.v1` JSON, both ways.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const WATCH: &str = "https://music.youtube.com/watch?v=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    M3u8,
    Xspf,
    Csv,
    Json,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::M3u8 => "m3u8",
            Self::Xspf => "xspf",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    /// From a file name's extension (`.m3u` reads as M3U8).
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "m3u" | "m3u8" => Some(Self::M3u8),
            "xspf" => Some(Self::Xspf),
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// A track as it goes out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExportTrack {
    /// Video id (`local:…` for local files).
    pub video_id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub isrc: Option<String>,
    /// Unix seconds.
    pub added_at: i64,
    /// File on disk (downloaded or local), if any.
    pub path: Option<String>,
}

impl ExportTrack {
    fn url(&self) -> Option<String> {
        (!self.video_id.starts_with("local:")).then(|| format!("{WATCH}{}", self.video_id))
    }
}

/// What a file says about one entry.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportEntry {
    pub video_id: Option<String>,
    pub path: Option<String>,
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportedPlaylist {
    pub name: Option<String>,
    pub description: Option<String>,
    pub entries: Vec<ImportEntry>,
}

/// ISO-8601 UTC for Unix seconds (`2025-10-09T08:53:20Z`).
pub fn iso8601(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Civil date from days (Howard Hinnant's algorithm).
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
        secs / 60 % 60,
        secs % 60
    )
}

/// The 11-character id in a YouTube / YouTube Music URL, or a bare id.
pub fn video_id_from(text: &str) -> Option<String> {
    let t = text.trim();
    let valid = |s: &str| {
        s.len() == 11
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if valid(t) {
        return Some(t.to_owned());
    }
    let candidate = match t.find("v=") {
        Some(i) => &t[i + 2..],
        None => &t[t.find("youtu.be/")? + 9..],
    };
    let id: String = candidate
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    valid(&id).then_some(id)
}

fn relative(path: &str, base: Option<&Path>) -> String {
    let Some(base) = base else {
        return path.to_owned();
    };
    Path::new(path)
        .strip_prefix(base)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_owned())
}

/// M3U8; with `base`, file paths under it are written relative to it.
pub fn to_m3u8(name: &str, tracks: &[ExportTrack], base: Option<&Path>) -> String {
    let mut out = format!("#EXTM3U\n#PLAYLIST:{}\n", name.replace('\n', " "));
    for t in tracks {
        let secs = t.duration_ms.map_or(-1, |ms| (ms / 1000) as i64);
        let label = if t.artists.is_empty() {
            t.title.clone()
        } else {
            format!("{} - {}", t.artists.join(", "), t.title)
        };
        let target = match (&t.path, t.url()) {
            (Some(p), _) => relative(p, base),
            (None, Some(u)) => u,
            (None, None) => continue,
        };
        out.push_str(&format!(
            "#EXTINF:{secs},{}\n{target}\n",
            label.replace('\n', " ")
        ));
    }
    out
}

fn xml(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

pub fn to_xspf(name: &str, tracks: &[ExportTrack]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n",
    );
    out.push_str(&format!("  <title>{}</title>\n  <trackList>\n", xml(name)));
    for t in tracks {
        out.push_str("    <track>\n");
        let location = t
            .path
            .as_ref()
            .map(|p| format!("file:///{}", p.replace('\\', "/").trim_start_matches('/')))
            .or_else(|| t.url());
        if let Some(l) = location {
            out.push_str(&format!("      <location>{}</location>\n", xml(&l)));
        }
        out.push_str(&format!("      <title>{}</title>\n", xml(&t.title)));
        if !t.artists.is_empty() {
            out.push_str(&format!(
                "      <creator>{}</creator>\n",
                xml(&t.artists.join(", "))
            ));
        }
        if let Some(a) = &t.album {
            out.push_str(&format!("      <album>{}</album>\n", xml(a)));
        }
        if let Some(d) = t.duration_ms {
            out.push_str(&format!("      <duration>{d}</duration>\n"));
        }
        if let Some(u) = t.url() {
            out.push_str(&format!("      <identifier>{}</identifier>\n", xml(&u)));
        }
        out.push_str("    </track>\n");
    }
    out.push_str("  </trackList>\n</playlist>\n");
    out
}

pub fn to_csv(tracks: &[ExportTrack]) -> Result<Vec<u8>> {
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record([
        "title",
        "artists",
        "album",
        "duration_s",
        "video_id",
        "isrc",
        "url",
        "added_at",
    ])
    .map_err(|e| Error::Format(e.to_string()))?;
    for t in tracks {
        w.write_record([
            t.title.as_str(),
            &t.artists.join(", "),
            t.album.as_deref().unwrap_or(""),
            &t.duration_ms
                .map(|d| (d / 1000).to_string())
                .unwrap_or_default(),
            &t.video_id,
            t.isrc.as_deref().unwrap_or(""),
            &t.url().unwrap_or_default(),
            &iso8601(t.added_at),
        ])
        .map_err(|e| Error::Format(e.to_string()))?;
    }
    let body = w.into_inner().map_err(|e| Error::Format(e.to_string()))?;
    // UTF-8 BOM so Excel reads accents correctly.
    let mut out = vec![0xEF, 0xBB, 0xBF];
    out.extend(body);
    Ok(out)
}

#[derive(Serialize, Deserialize)]
struct JsonPlaylist {
    format: String,
    name: String,
    description: Option<String>,
    exported_at: String,
    tracks: Vec<JsonTrack>,
}

#[derive(Serialize, Deserialize)]
struct JsonTrack {
    video_id: String,
    title: String,
    artists: Vec<String>,
    album: Option<String>,
    duration_ms: Option<u64>,
    isrc: Option<String>,
    added_at: String,
}

const JSON_FORMAT: &str = "sonora.playlist.v1";

pub fn to_json(
    name: &str,
    description: Option<&str>,
    exported_at: i64,
    tracks: &[ExportTrack],
) -> Result<String> {
    let doc = JsonPlaylist {
        format: JSON_FORMAT.into(),
        name: name.into(),
        description: description.map(str::to_owned),
        exported_at: iso8601(exported_at),
        tracks: tracks
            .iter()
            .map(|t| JsonTrack {
                video_id: t.video_id.clone(),
                title: t.title.clone(),
                artists: t.artists.clone(),
                album: t.album.clone(),
                duration_ms: t.duration_ms,
                isrc: t.isrc.clone(),
                added_at: iso8601(t.added_at),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&doc).map_err(|e| Error::Format(e.to_string()))
}

// ---------------------------------------------------------------- reading

fn parse_m3u(text: &str, base: Option<&Path>) -> ImportedPlaylist {
    let mut out = ImportedPlaylist::default();
    let mut pending: Option<(Option<u64>, String)> = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line == "#EXTM3U" {
            continue;
        }
        if let Some(n) = line.strip_prefix("#PLAYLIST:") {
            out.name = Some(n.trim().to_owned());
        } else if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (secs, label) = info.split_once(',').unwrap_or((info, ""));
            let secs = secs.trim().parse::<i64>().ok().filter(|s| *s >= 0);
            pending = Some((secs.map(|s| s as u64 * 1000), label.trim().to_owned()));
        } else if !line.starts_with('#') {
            let (duration_ms, label) = pending.take().unwrap_or((None, String::new()));
            let (artists, title) = match label.split_once(" - ") {
                Some((a, t)) => (vec![a.trim().to_owned()], Some(t.trim().to_owned())),
                None if !label.is_empty() => (Vec::new(), Some(label)),
                None => (Vec::new(), None),
            };
            let mut entry = ImportEntry {
                title,
                artists,
                duration_ms,
                ..ImportEntry::default()
            };
            if line.starts_with("http") {
                entry.video_id = video_id_from(line);
            } else {
                let p = Path::new(line);
                let full = match base {
                    Some(b) if p.is_relative() => b.join(p),
                    _ => p.to_path_buf(),
                };
                entry.path = Some(full.to_string_lossy().into_owned());
            }
            out.entries.push(entry);
        }
    }
    out
}

/// Applies the text of a finished XSPF element.
fn apply_xspf(
    out: &mut ImportedPlaylist,
    current: Option<&mut ImportEntry>,
    tag: &str,
    value: &str,
) {
    let value = value.trim().to_owned();
    if value.is_empty() {
        return;
    }
    let Some(c) = current else {
        if tag == "title" {
            out.name = Some(value);
        }
        return;
    };
    match tag {
        "title" => c.title = Some(value),
        "creator" => c.artists = vec![value],
        "album" => c.album = Some(value),
        "duration" => c.duration_ms = value.parse().ok(),
        "location" | "identifier" => {
            if let Some(p) = value.strip_prefix("file://") {
                let p = p.trim_start_matches('/');
                // "file:///C:/x" → "C:/x"; "file:///home/x" → "/home/x".
                let path = if p.get(1..2) == Some(":") {
                    p.to_owned()
                } else {
                    format!("/{p}")
                };
                c.path.get_or_insert(path);
            } else if c.video_id.is_none() {
                c.video_id = video_id_from(&value);
            }
        }
        _ => {}
    }
}

fn parse_xspf(text: &str) -> Result<ImportedPlaylist> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(text);
    let mut out = ImportedPlaylist::default();
    let mut current: Option<ImportEntry> = None;
    // Text of the element being read (entities arrive as separate events).
    let mut buf = String::new();
    loop {
        match reader
            .read_event()
            .map_err(|e| Error::Format(format!("XSPF: {e}")))?
        {
            Event::Start(e) => {
                buf.clear();
                if e.local_name().as_ref() == b"track" {
                    current = Some(ImportEntry::default());
                }
            }
            Event::Text(t) => {
                if let Ok(d) = t.decode() {
                    buf.push_str(&d);
                }
            }
            Event::GeneralRef(r) => {
                let ch = match r.as_ref() {
                    b"amp" => Some('&'),
                    b"lt" => Some('<'),
                    b"gt" => Some('>'),
                    b"quot" => Some('"'),
                    b"apos" => Some('\''),
                    _ => r.resolve_char_ref().ok().flatten(),
                };
                if let Some(c) = ch {
                    buf.push(c);
                }
            }
            Event::End(e) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "track" {
                    if let Some(entry) = current.take() {
                        out.entries.push(entry);
                    }
                } else {
                    apply_xspf(&mut out, current.as_mut(), &tag, &buf);
                }
                buf.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// CSV with a header: ours, and common ones from other tools (Exportify:
/// "Track Name", "Artist Name(s)", "Album Name", "Duration (ms)").
fn parse_csv(bytes: &[u8]) -> Result<ImportedPlaylist> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let headers: Vec<String> = r
        .headers()
        .map_err(|e| Error::Format(e.to_string()))?
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let col = |names: &[&str]| headers.iter().position(|h| names.contains(&h.as_str()));
    let title = col(&["title", "track name", "name", "track"]);
    let artists = col(&["artists", "artist name(s)", "artist", "artist name"]);
    let album = col(&["album", "album name"]);
    let secs = col(&["duration_s"]);
    let ms = col(&["duration (ms)", "duration_ms"]);
    let id = col(&["video_id"]);
    let url = col(&["url", "link"]);
    let mut out = ImportedPlaylist::default();
    for rec in r.records() {
        let rec = rec.map_err(|e| Error::Format(e.to_string()))?;
        let get = |i: Option<usize>| {
            i.and_then(|i| rec.get(i))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let entry = ImportEntry {
            video_id: get(id)
                .filter(|v| !v.starts_with("local:"))
                .and_then(|v| video_id_from(&v))
                .or_else(|| get(url).and_then(|u| video_id_from(&u))),
            path: None,
            title: get(title),
            artists: get(artists)
                .map(|a| {
                    a.split([',', ';'])
                        .map(|x| x.trim().to_owned())
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            album: get(album),
            duration_ms: get(ms).and_then(|v| v.parse().ok()).or_else(|| {
                get(secs)
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|s| s * 1000)
            }),
        };
        if entry.video_id.is_some() || entry.title.is_some() {
            out.entries.push(entry);
        }
    }
    Ok(out)
}

fn parse_json(text: &str) -> Result<ImportedPlaylist> {
    let doc: JsonPlaylist =
        serde_json::from_str(text).map_err(|e| Error::Format(format!("JSON: {e}")))?;
    if doc.format != JSON_FORMAT {
        return Err(Error::Format(format!("unknown format {}", doc.format)));
    }
    Ok(ImportedPlaylist {
        name: Some(doc.name),
        description: doc.description,
        entries: doc
            .tracks
            .into_iter()
            .map(|t| ImportEntry {
                video_id: (!t.video_id.starts_with("local:")).then_some(t.video_id),
                path: None,
                title: Some(t.title),
                artists: t.artists,
                album: t.album,
                duration_ms: t.duration_ms,
            })
            .collect(),
    })
}

/// Reads a playlist file; relative M3U paths resolve against `base`.
pub fn parse(bytes: &[u8], format: Format, base: Option<&Path>) -> Result<ImportedPlaylist> {
    let text = || {
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(b).into_owned()
    };
    match format {
        Format::M3u8 => Ok(parse_m3u(&text(), base)),
        Format::Xspf => parse_xspf(&text()),
        Format::Csv => parse_csv(bytes),
        Format::Json => parse_json(&text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks() -> Vec<ExportTrack> {
        vec![
            ExportTrack {
                video_id: "abcdefghijk".into(),
                title: "Jóga, \"live\" <1997>".into(),
                artists: vec!["Björk".into()],
                album: Some("Homogenic".into()),
                duration_ms: Some(305_000),
                isrc: None,
                added_at: 1_760_000_000,
                path: None,
            },
            ExportTrack {
                video_id: "local:0011".into(),
                title: "Demo".into(),
                artists: vec![],
                album: None,
                duration_ms: None,
                isrc: None,
                added_at: 0,
                path: Some("/music/me/demo.flac".into()),
            },
        ]
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_760_000_000), "2025-10-09T08:53:20Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn video_ids_from_urls() {
        assert_eq!(
            video_id_from("https://music.youtube.com/watch?v=abcdefghijk&list=x").as_deref(),
            Some("abcdefghijk")
        );
        assert_eq!(
            video_id_from("https://youtu.be/abcdefghijk?t=3").as_deref(),
            Some("abcdefghijk")
        );
        assert_eq!(video_id_from("abcdefghijk").as_deref(), Some("abcdefghijk"));
        assert_eq!(video_id_from("https://example.com/x"), None);
    }

    #[test]
    fn m3u8_round_trip_with_relative_paths() {
        let text = to_m3u8("Mine", &tracks(), Some(Path::new("/music")));
        assert!(text.starts_with("#EXTM3U\n#PLAYLIST:Mine\n"));
        assert!(text.contains("#EXTINF:305,Björk - Jóga"));
        assert!(text.contains("https://music.youtube.com/watch?v=abcdefghijk"));
        // Relative to the export folder (the separator is kept as written).
        assert!(text.contains("\nme/demo.flac\n") || text.contains("\nme\\demo.flac\n"));
        assert!(!text.contains("/music/me"));
        let back = parse(text.as_bytes(), Format::M3u8, Some(Path::new("/music"))).unwrap();
        assert_eq!(back.name.as_deref(), Some("Mine"));
        assert_eq!(back.entries[0].video_id.as_deref(), Some("abcdefghijk"));
        assert_eq!(back.entries[0].artists, ["Björk"]);
        assert_eq!(back.entries[0].duration_ms, Some(305_000));
        assert_eq!(
            back.entries[1].path.as_deref().map(Path::new),
            Some(Path::new("/music").join("me").join("demo.flac").as_path())
        );
    }

    #[test]
    fn xspf_round_trip_escapes_text() {
        let text = to_xspf("A & B", &tracks());
        assert!(text.contains("<title>A &amp; B</title>"));
        assert!(text.contains("&lt;1997&gt;"));
        let back = parse(text.as_bytes(), Format::Xspf, None).unwrap();
        assert_eq!(back.name.as_deref(), Some("A & B"));
        assert_eq!(back.entries.len(), 2);
        assert_eq!(
            back.entries[0].title.as_deref(),
            Some("Jóga, \"live\" <1997>")
        );
        assert_eq!(back.entries[0].video_id.as_deref(), Some("abcdefghijk"));
        assert_eq!(back.entries[1].path.as_deref(), Some("/music/me/demo.flac"));
    }

    #[test]
    fn csv_has_bom_and_reads_ours_and_exportify() {
        let bytes = to_csv(&tracks()).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let back = parse(&bytes, Format::Csv, None).unwrap();
        assert_eq!(back.entries[0].video_id.as_deref(), Some("abcdefghijk"));
        assert_eq!(
            back.entries[0].title.as_deref(),
            Some("Jóga, \"live\" <1997>")
        );
        assert_eq!(back.entries[1].video_id, None);
        let exportify = "Track URI,Track Name,Artist Name(s),Album Name,Duration (ms)\n\
                         spotify:track:1,Get Lucky,\"Daft Punk, Pharrell Williams\",RAM,369626\n";
        let e = parse(exportify.as_bytes(), Format::Csv, None).unwrap();
        assert_eq!(e.entries[0].title.as_deref(), Some("Get Lucky"));
        assert_eq!(e.entries[0].artists, ["Daft Punk", "Pharrell Williams"]);
        assert_eq!(e.entries[0].duration_ms, Some(369_626));
        assert_eq!(e.entries[0].video_id, None);
    }

    #[test]
    fn json_is_lossless() {
        let text = to_json("Mine", Some("desc"), 1_760_000_000, &tracks()).unwrap();
        assert!(text.contains("\"format\": \"sonora.playlist.v1\""));
        let back = parse(text.as_bytes(), Format::Json, None).unwrap();
        assert_eq!(back.description.as_deref(), Some("desc"));
        assert_eq!(back.entries[0].album.as_deref(), Some("Homogenic"));
        assert!(parse(b"{\"format\":\"other\"}", Format::Json, None).is_err());
    }

    #[test]
    fn formats_from_extensions() {
        assert_eq!(Format::from_path(Path::new("a.M3U")), Some(Format::M3u8));
        assert_eq!(Format::from_path(Path::new("a.xspf")), Some(Format::Xspf));
        assert_eq!(Format::from_path(Path::new("a.txt")), None);
    }
}
