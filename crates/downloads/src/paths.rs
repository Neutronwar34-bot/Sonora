//! Destination paths: `<root>/<Album artist>/<Album>/<NN> - <Title>.<ext>`, or
//! `<root>/<Artist>/Sencillos/<Title>.<ext>` without an album. Names are made
//! safe for Windows, macOS and Linux.

use std::path::{Path, PathBuf};

/// Longest file-name component we produce (bytes), well under every FS limit.
const MAX_COMPONENT: usize = 120;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Makes `name` usable as one path component on every platform.
pub fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // Windows drops trailing dots and spaces; a leading dot hides files elsewhere.
    let trimmed = out.trim_matches(|c: char| c == '.' || c == ' ');
    out = trimmed.to_owned();
    if out.len() > MAX_COMPONENT {
        let mut cut = MAX_COMPONENT;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out = out.trim_end_matches(['.', ' ']).to_owned();
    }
    let stem = out.split('.').next().unwrap_or("").to_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// What the destination depends on.
#[derive(Debug, Clone)]
pub struct Placement<'a> {
    pub title: &'a str,
    /// Album artist, or the track's first artist.
    pub artist: &'a str,
    pub album: Option<&'a str>,
    pub track_no: Option<u32>,
    pub ext: &'a str,
}

/// Localized folder name for tracks without an album.
pub const SINGLES_DIR: &str = "Sencillos";

pub fn destination(root: &Path, p: &Placement<'_>) -> PathBuf {
    let artist = sanitize(if p.artist.trim().is_empty() {
        "Unknown"
    } else {
        p.artist
    });
    let file = match p.track_no {
        Some(n) if p.album.is_some() => format!("{n:02} - {}", p.title),
        _ => p.title.to_owned(),
    };
    let file = format!("{}.{}", sanitize(&file), p.ext);
    match p.album.filter(|a| !a.trim().is_empty()) {
        Some(album) => root.join(artist).join(sanitize(album)).join(file),
        None => root.join(artist).join(SINGLES_DIR).join(file),
    }
}

/// `path`, or `path (2)`, `path (3)`… if another file already uses it.
pub fn unique(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_for_every_platform() {
        assert_eq!(sanitize("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(sanitize("  ...hidden. "), "hidden");
        assert_eq!(sanitize("con"), "_con");
        assert_eq!(sanitize("Com1.txt"), "_Com1.txt");
        assert_eq!(sanitize("a\tb\nc"), "a b c");
        assert_eq!(sanitize(""), "_");
        let long = "ñ".repeat(100);
        let s = sanitize(&long);
        assert!(s.len() <= MAX_COMPONENT && s.chars().all(|c| c == 'ñ'));
    }

    #[test]
    fn album_and_single_layouts() {
        let root = Path::new("/music");
        let album = destination(
            root,
            &Placement {
                title: "Tití Me Preguntó",
                artist: "Bad Bunny",
                album: Some("Un Verano Sin Ti"),
                track_no: Some(5),
                ext: "m4a",
            },
        );
        assert_eq!(
            album,
            root.join("Bad Bunny")
                .join("Un Verano Sin Ti")
                .join("05 - Tití Me Preguntó.m4a")
        );
        let single = destination(
            root,
            &Placement {
                title: "Song/Remix",
                artist: "",
                album: None,
                track_no: Some(1),
                ext: "m4a",
            },
        );
        assert_eq!(
            single,
            root.join("Unknown")
                .join(SINGLES_DIR)
                .join("Song_Remix.m4a")
        );
    }

    #[test]
    fn unique_adds_a_counter() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.m4a");
        assert_eq!(unique(p.clone()), p);
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(unique(p.clone()), dir.path().join("a (2).m4a"));
    }
}
