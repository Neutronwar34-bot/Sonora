//! Sonora's DJ (T5.8): Spotify's DJ can't be brought over, so Sonora has its
//! own. The listener asks in plain words ("algo tranquilo", "rock de los
//! 2000", "lo que escuchaba en junio", "algo como Bad Bunny", "sorpréndeme");
//! the request is read with simple rules (no AI service, nothing paid) and
//! answered with a set of songs and what the DJ says between blocks.

use std::collections::HashSet;

use serde::Serialize;
use sonora_common::cache::unix_now;
use sonora_common::{ShelfItem, Track, WatchSeed};
use sonora_library::mixes;
use sonora_library::taste;
use sonora_ytm::Ytm;
use sonora_ytm::search::SearchFilter;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

const SET_SIZE: usize = 30;
/// The DJ talks every this many songs.
const BLOCK: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Chill,
    Party,
    Sad,
    Focus,
    Workout,
    Romantic,
}

/// What the listener asked for (several parts may combine).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub genre: Option<&'static str>,
    pub mood: Option<Mood>,
    pub decade: Option<i64>,
    pub artist: Option<String>,
    /// 1–12.
    pub month: Option<u32>,
    pub discover: bool,
    pub favorites: bool,
}

/// A line the DJ says before the song at `index` of the set.
#[derive(Debug, Clone, Serialize, Type)]
pub struct DjLine {
    pub index: u32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct DjSet {
    /// What the set is ("Rock de los 2000", "Para ti").
    pub title: String,
    /// What the DJ says first.
    pub intro: String,
    pub tracks: Vec<Track>,
    pub lines: Vec<DjLine>,
}

fn has(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

const MONTHS: &[(&str, u32)] = &[
    ("enero", 1),
    ("january", 1),
    ("febrero", 2),
    ("february", 2),
    ("marzo", 3),
    ("march", 3),
    ("abril", 4),
    ("april", 4),
    ("mayo", 5),
    ("may ", 5),
    ("junio", 6),
    ("june", 6),
    ("julio", 7),
    ("july", 7),
    ("agosto", 8),
    ("august", 8),
    ("septiembre", 9),
    ("setiembre", 9),
    ("september", 9),
    ("octubre", 10),
    ("october", 10),
    ("noviembre", 11),
    ("november", 11),
    ("diciembre", 12),
    ("december", 12),
];

/// The genre a text names (by its tag keywords or a common Spanish name).
fn genre_in(t: &str) -> Option<&'static str> {
    taste::GENRES
        .iter()
        .find(|(g, words)| {
            words.iter().any(|w| t.contains(&format!(" {w}")))
                || match *g {
                    "reggaeton" => has(t, &["reguet", "regueton"]),
                    "electronic" => has(t, &["electr"]),
                    "classical" => has(t, &["clásica", "clasica"]),
                    "christian" => has(t, &["cristian"]),
                    "latin" => has(t, &["latin"]),
                    _ => false,
                }
        })
        .map(|(g, _)| *g)
}

/// Whether `name` starts with a word of `genre` ("rock de los 2000").
fn starts_with_genre(name: &str, genre: &str) -> bool {
    taste::GENRES
        .iter()
        .find(|(g, _)| *g == genre)
        .is_some_and(|(_, words)| words.iter().any(|w| name.starts_with(w)))
}

/// Reads a request in Spanish or English.
pub fn parse(text: &str) -> Request {
    let t = format!(" {} ", text.to_lowercase());
    let mood = if has(
        &t,
        &[
            "tranquil", "relaj", "chill", "calm", "suave", "dormir", "sleep", "relax",
        ],
    ) {
        Some(Mood::Chill)
    } else if has(
        &t,
        &[
            "fiesta", "bailar", "party", "dance", "animad", "prender", "perreo", "rumba",
        ],
    ) {
        Some(Mood::Party)
    } else if has(
        &t,
        &[
            "triste",
            "sad",
            "llorar",
            "melanc",
            "despecho",
            "heartbreak",
            "depre",
        ],
    ) {
        Some(Mood::Sad)
    } else if has(
        &t,
        &["concentr", "estudi", "focus", "study", "trabajar", "work "],
    ) {
        Some(Mood::Focus)
    } else if has(
        &t,
        &["gym", "entren", "ejercicio", "workout", "correr", "running"],
    ) {
        Some(Mood::Workout)
    } else if has(&t, &["romant", "amor", "love", "enamor"]) {
        Some(Mood::Romantic)
    } else {
        None
    };
    let mut r = Request {
        mood,
        ..Request::default()
    };
    // Genres by their tag keywords, plus common Spanish names.
    r.genre = genre_in(&t);
    // Decades: "2000s", "los 2000", "80s", "de los 90".
    for word in t.split(|c: char| !c.is_ascii_alphanumeric()) {
        let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
        let decade = match digits.len() {
            4 => digits
                .parse::<i64>()
                .ok()
                .filter(|y| (1950..=2030).contains(y) && y % 10 == 0),
            2 => digits
                .parse::<i64>()
                .ok()
                .filter(|y| y % 10 == 0)
                .map(|y| if y >= 50 { 1900 + y } else { 2000 + y }),
            _ => None,
        };
        if decade.is_some() {
            r.decade = decade;
            break;
        }
    }
    r.month = MONTHS
        .iter()
        .find(|(name, _)| t.contains(&format!(" {name}")))
        .map(|(_, m)| *m);
    r.discover = has(
        &t,
        &[
            "nuev",
            "sorpr",
            "descubr",
            "surprise",
            "new ",
            "discover",
            "algo distinto",
        ],
    );
    r.favorites = has(
        &t,
        &["favorit", "me gusta", "mis canciones", "favorite", "liked"],
    );
    // An artist: "como X", "parecido a X", "de X", "pon X", "like X", "play X".
    for key in [
        "parecido a ",
        "parecida a ",
        "algo como ",
        "como ",
        "similar to ",
        "like ",
        "pon ",
        "ponme ",
        "play ",
        "de ",
    ] {
        if let Some(pos) = t.find(key) {
            let rest = t[pos + key.len()..].trim();
            let name: String = rest
                .split([',', '.', '!', '?'])
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            let generic = name.is_empty()
                || name.chars().next().is_some_and(|c| c.is_ascii_digit())
                || ["los ", "las ", "algo", "música", "musica", "lo que", "mis "]
                    .iter()
                    .any(|w| name.starts_with(w))
                || genre_in(&format!(" {name}")).is_some_and(|g| starts_with_genre(&name, g))
                || MONTHS.iter().any(|(m, _)| name.starts_with(m.trim()));
            if !generic {
                // A genre word inside the artist's name ("Daft Punk") is not
                // a genre request.
                r.genre = genre_in(&t.replacen(&name, " ", 1));
                r.artist = Some(name);
                break;
            }
        }
    }
    r
}

/// Words for the set's title and lines.
struct Words {
    es: bool,
}

impl Words {
    fn mood(&self, m: Mood) -> &'static str {
        match (m, self.es) {
            (Mood::Chill, true) => "algo tranquilo",
            (Mood::Chill, false) => "something chill",
            (Mood::Party, true) => "fiesta",
            (Mood::Party, false) => "party",
            (Mood::Sad, true) => "para sentir",
            (Mood::Sad, false) => "in your feelings",
            (Mood::Focus, true) => "para concentrarte",
            (Mood::Focus, false) => "to focus",
            (Mood::Workout, true) => "para entrenar",
            (Mood::Workout, false) => "to work out",
            (Mood::Romantic, true) => "romántica",
            (Mood::Romantic, false) => "romantic",
        }
    }

    fn mood_query(m: Mood) -> &'static str {
        match m {
            Mood::Chill => "chill relaxing",
            Mood::Party => "party hits",
            Mood::Sad => "sad songs",
            Mood::Focus => "focus instrumental",
            Mood::Workout => "workout energy",
            Mood::Romantic => "love songs",
        }
    }
}

fn first_artist(t: &Track) -> String {
    t.artists
        .iter()
        .map(|a| a.name.as_str())
        .next()
        .unwrap_or("")
        .to_owned()
}

async fn radio(ytm: &Ytm, video_id: &str) -> Vec<Track> {
    let seed = WatchSeed {
        video_id: Some(video_id.to_owned()),
        playlist_id: None,
        params: None,
    };
    ytm.get_watch_playlist(&seed, true, None)
        .await
        .map(|w| w.tracks)
        .unwrap_or_default()
}

async fn search_songs(ytm: &Ytm, query: &str, n: usize) -> Vec<Track> {
    ytm.search(query, Some(SearchFilter::Songs), None)
        .await
        .map(|p| {
            p.items
                .into_iter()
                .filter_map(|i| match i {
                    ShelfItem::Track(t) => Some(t),
                    _ => None,
                })
                .take(n)
                .collect()
        })
        .unwrap_or_default()
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `month` of the last 12 months as unix seconds [start, end), given the
/// listener's current year and month.
fn month_range(month: u32, year_now: i32, month_now: u32) -> (i64, i64) {
    let year = i64::from(if month > month_now {
        year_now - 1
    } else {
        year_now
    });
    let start = days_from_civil(year, month, 1) * 86_400;
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    (start, days_from_civil(ny, nm, 1) * 86_400)
}

/// The listener's local clock (sent by the page: Rust has no time zone).
#[derive(Debug, Clone, Copy, serde::Deserialize, Type)]
pub struct LocalNow {
    pub year: i32,
    pub month: u32,
    pub hour: u32,
}

/// Builds the set for `text` (empty: "for you").
pub async fn request(app: &AppHandle, text: &str, local: LocalNow) -> AppResult<DjSet> {
    let state = app.state::<AppState>();
    let ytm = state
        .ytm
        .clone()
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "catalog unavailable"))?;
    let es = state
        .settings
        .lock()
        .map(|s| !matches!(s.appearance.language, sonora_common::settings::Language::En))
        .unwrap_or(true);
    let words = Words { es };
    let db = state.db().await?;
    let now = unix_now();
    let req = parse(text);
    let (artists, tags, heard) = db.read(move |c| {
        Ok((
            taste::artist_affinity(c, now)?,
            taste::all_tags(c)?,
            mixes::heard_track_ids(c)?,
        ))
    })?;
    let top_genre = taste::genre_weights(&artists, &tags)
        .first()
        .map(|(g, _)| *g);

    let mut known: Vec<Track> = Vec::new();
    let mut fresh: Vec<Track> = Vec::new();
    let mut title_parts: Vec<String> = Vec::new();

    if let Some(name) = &req.artist {
        title_parts.push(if es {
            format!("Como {name}")
        } else {
            format!("Like {name}")
        });
        let found = ytm
            .search(name, Some(SearchFilter::Artists), None)
            .await
            .ok()
            .and_then(|p| {
                p.items.into_iter().find_map(|i| match i {
                    ShelfItem::Artist(a) => Some(a),
                    _ => None,
                })
            });
        if let Some(a) = found
            && let Ok(page) = ytm.get_artist(&a.id).await
        {
            if let Some(seed) = page.top_tracks.first() {
                fresh.extend(radio(&ytm, &seed.video_id).await);
            }
            known.extend(page.top_tracks.into_iter().take(5));
        } else {
            fresh.extend(search_songs(&ytm, name, 20).await);
        }
    }
    if let Some(month) = req.month {
        let (from, to) = month_range(month, local.year, local.month);
        let got = db.read(move |c| taste::played_between(c, from, to, SET_SIZE))?;
        title_parts.push(if es {
            format!("Lo que escuchabas en {}", month_name(month, true))
        } else {
            format!("What you played in {}", month_name(month, false))
        });
        known.extend(got);
    }
    if let Some(decade) = req.decade {
        title_parts.push(if es {
            format!("Los {decade}s")
        } else {
            format!("The {decade}s")
        });
        let got = db.read(move |c| taste::decade_tracks(c, decade, 20))?;
        if let Some(seed) = got.first() {
            fresh.extend(
                radio(&ytm, &seed.video_id)
                    .await
                    .into_iter()
                    .filter(|t| t.year.is_none_or(|y| (i64::from(y) / 10) * 10 == decade)),
            );
        }
        if got.is_empty() {
            let genre = req.genre.or(top_genre).map(genre_query).unwrap_or("");
            fresh.extend(search_songs(&ytm, &format!("{genre} {decade}s hits"), 25).await);
        }
        known.extend(got);
    }
    if let Some(genre) = req.genre {
        title_parts.push(genre_title(genre, es));
        let ids: Vec<String> = taste::artists_of_genre(genre, &artists, &tags)
            .into_iter()
            .take(8)
            .map(|a| a.id.clone())
            .collect();
        let got = db.read(move |c| taste::known_tracks_by(c, &ids, 20))?;
        for seed in got.iter().take(2) {
            fresh.extend(radio(&ytm, &seed.video_id).await);
        }
        if got.is_empty() {
            fresh.extend(search_songs(&ytm, &format!("{} hits", genre_query(genre)), 25).await);
        }
        known.extend(got);
    }
    if let Some(mood) = req.mood {
        title_parts.push(words.mood(mood).to_owned());
        let genre = req.genre.or(top_genre).map(genre_query).unwrap_or("");
        fresh.extend(search_songs(&ytm, &format!("{} {genre}", Words::mood_query(mood)), 25).await);
    }
    if req.favorites {
        title_parts.push(if es {
            "Tus favoritas".into()
        } else {
            "Your favorites".into()
        });
        known.extend(db.read(|c| taste::favorite_tracks(c, SET_SIZE))?);
    }
    if req.discover {
        title_parts.push(if es {
            "Algo nuevo".into()
        } else {
            "Something new".into()
        });
        for a in artists
            .iter()
            .filter(|a| !a.id.starts_with("name:"))
            .take(4)
        {
            let ids = vec![a.id.clone()];
            let seeds = db.read(move |c| taste::known_tracks_by(c, &ids, 1))?;
            if let Some(seed) = seeds.first() {
                fresh.extend(
                    radio(&ytm, &seed.video_id)
                        .await
                        .into_iter()
                        .filter(|t| !heard.contains(&t.video_id)),
                );
            }
        }
    }
    // Nothing understood (or nothing asked): the listener's own mix.
    if known.is_empty() && fresh.is_empty() {
        title_parts.clear();
        title_parts.push(if es {
            "Para ti".into()
        } else {
            "For you".into()
        });
        let ids: Vec<String> = artists.iter().take(6).map(|a| a.id.clone()).collect();
        known = db.read(move |c| taste::known_tracks_by(c, &ids, 20))?;
        for seed in known.iter().take(3) {
            fresh.extend(radio(&ytm, &seed.video_id).await);
        }
        if known.is_empty() && fresh.is_empty() {
            fresh = search_songs(
                &ytm,
                if es {
                    "éxitos del momento"
                } else {
                    "top hits"
                },
                25,
            )
            .await;
        }
    }

    // Discovery sets lean on new songs; the rest on a balanced mix.
    let mut seen = HashSet::new();
    let known: Vec<Track> = known
        .into_iter()
        .filter(|t| seen.insert(t.video_id.clone()))
        .collect();
    let fresh: Vec<Track> = fresh
        .into_iter()
        .filter(|t| seen.insert(t.video_id.clone()))
        .collect();
    let tracks = if req.discover {
        mixes::limit_runs(fresh.into_iter().chain(known).take(SET_SIZE).collect(), 2)
    } else {
        mixes::assemble_mix(&known, &fresh, SET_SIZE)
    };
    if tracks.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, "nothing found for that"));
    }
    let title = title_parts.join(" · ");
    let intro = intro_for(&title, &tracks, local.hour, es);
    let lines = lines_for(&tracks, &heard, es);
    Ok(DjSet {
        title,
        intro,
        tracks,
        lines,
    })
}

fn month_name(m: u32, es: bool) -> &'static str {
    const ES: [&str; 12] = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let i = (m.clamp(1, 12) - 1) as usize;
    if es { ES[i] } else { EN[i] }
}

/// Search words for a canonical genre.
pub fn genre_query(g: &str) -> &'static str {
    match g {
        "reggaeton" => "reggaeton",
        "kpop" => "k-pop",
        "jpop" => "j-pop anime",
        "metal" => "metal",
        "punk" => "punk rock",
        "hiphop" => "hip hop rap",
        "rnb" => "r&b soul",
        "electronic" => "electronic dance",
        "indie" => "indie alternative",
        "rock" => "rock",
        "latin" => "latin salsa cumbia",
        "jazz" => "jazz",
        "classical" => "classical piano soundtrack",
        "country" => "country",
        "folk" => "folk acoustic",
        "reggae" => "reggae",
        "christian" => "christian worship",
        _ => "pop",
    }
}

fn genre_title(g: &str, es: bool) -> String {
    let name = match (g, es) {
        ("hiphop", true) => "Hip hop",
        ("hiphop", false) => "Hip hop",
        ("rnb", _) => "R&B",
        ("electronic", true) => "Electrónica",
        ("electronic", false) => "Electronic",
        ("classical", true) => "Clásica",
        ("classical", false) => "Classical",
        ("christian", true) => "Cristiana",
        ("christian", false) => "Christian",
        ("latin", true) => "Latina",
        ("latin", false) => "Latin",
        ("kpop", _) => "K-pop",
        ("jpop", _) => "J-pop",
        ("reggaeton", true) => "Reguetón",
        _ => "",
    };
    if name.is_empty() {
        let mut c = g.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    } else {
        name.to_owned()
    }
}

fn intro_for(title: &str, tracks: &[Track], hour: u32, es: bool) -> String {
    let first = &tracks[0];
    let hello = match (hour, es) {
        (5..=11, true) => "¡Buenos días!",
        (12..=19, true) => "¡Buenas tardes!",
        (_, true) => "¡Buenas noches!",
        (5..=11, false) => "Good morning!",
        (12..=19, false) => "Good afternoon!",
        (_, false) => "Good evening!",
    };
    if es {
        format!(
            "{hello} Soy tu DJ de Sonora. Esto es {title}: {} canciones elegidas para ti. Empezamos con «{}» de {}.",
            tracks.len(),
            first.title,
            first_artist(first)
        )
    } else {
        format!(
            "{hello} I'm your Sonora DJ. This is {title}: {} songs picked for you. We start with “{}” by {}.",
            tracks.len(),
            first.title,
            first_artist(first)
        )
    }
}

/// Picks one of several wordings, steady for a given song (no two sets say
/// the same line for the same song in a row of blocks).
fn pick<'a>(id: &str, salt: usize, options: &[&'a str]) -> &'a str {
    let h = id.bytes().fold(salt as u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)));
    options[(h % options.len() as u64) as usize]
}

/// What the DJ says at the start of each block of songs: what kind of song
/// comes (new to the listener, an old one, one of theirs, the same artist
/// again), in several wordings, like a radio host instead of a template.
fn lines_for(tracks: &[Track], heard: &HashSet<String>, es: bool) -> Vec<DjLine> {
    let this_year = 1970 + unix_now() / (365 * 86_400 + 21_600);
    let mut out = Vec::new();
    for (i, t) in tracks.iter().enumerate().skip(BLOCK).step_by(BLOCK) {
        let artist = first_artist(t);
        let title = &t.title;
        let new = !heard.contains(&t.video_id);
        let again = tracks[..i].iter().any(|p| first_artist(p) == artist);
        let old = t.year.filter(|y| this_year - i64::from(*y) >= 10);
        let n = i / BLOCK;
        let template = match (new, old, again, es) {
            (true, _, _, true) => pick(&t.video_id, n, &[
                "Algo que no has escuchado: «{t}» de {a}. Dime si te gusta.",
                "Te traigo algo nuevo: {a}, con «{t}». Si te gusta, dale like y te pongo más así.",
                "Primera vez por aquí para «{t}» de {a}. Creo que te va a gustar.",
            ]),
            (true, _, _, false) => pick(&t.video_id, n, &[
                "Something you haven't heard: “{t}” by {a}. Let me know if you like it.",
                "Here's something new: {a} with “{t}”. Like it and I'll play more like this.",
                "First time for “{t}” by {a}. I think you'll like this one.",
            ]),
            (false, Some(_), _, true) => pick(&t.video_id, n, &[
                "Volvemos a {y}: «{t}» de {a}.",
                "Un clásico de {y} que sigue sonando bien: «{t}», de {a}.",
                "Retrocedemos a {y} con {a} y «{t}».",
            ]),
            (false, Some(_), _, false) => pick(&t.video_id, n, &[
                "Back to {y}: “{t}” by {a}.",
                "A {y} classic that still hits: “{t}” by {a}.",
                "Rewinding to {y} with {a} and “{t}”.",
            ]),
            (false, None, true, true) => pick(&t.video_id, n, &[
                "Seguimos con {a}: «{t}».",
                "Más de {a}, porque sé que te gusta: «{t}».",
                "Otra de {a}: «{t}».",
            ]),
            (false, None, true, false) => pick(&t.video_id, n, &[
                "More {a}: “{t}”.",
                "Another one from {a}, because I know you like them: “{t}”.",
                "Staying with {a}: “{t}”.",
            ]),
            (false, None, false, true) => pick(&t.video_id, n, &[
                "Una de las tuyas: «{t}» de {a}.",
                "No te muevas, que viene «{t}» de {a}.",
                "Esta la tienes guardada: {a}, «{t}».",
                "Sube el volumen para «{t}» de {a}.",
            ]),
            (false, None, false, false) => pick(&t.video_id, n, &[
                "One of yours: “{t}” by {a}.",
                "Stay right there, here's “{t}” by {a}.",
                "You saved this one: {a}, “{t}”.",
                "Turn it up for “{t}” by {a}.",
            ]),
        };
        let year = old.map(|y| y.to_string()).unwrap_or_default();
        let text = template
            .replace("{t}", title)
            .replace("{a}", &artist)
            .replace("{y}", &year);
        out.push(DjLine {
            index: i as u32,
            text,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_spanish_requests() {
        let r = parse("Ponme algo tranquilo de rock de los 2000");
        assert_eq!(r.mood, Some(Mood::Chill));
        assert_eq!(r.genre, Some("rock"));
        assert_eq!(r.decade, Some(2000));
        assert!(r.artist.is_none());

        let r = parse("lo que escuchaba en junio");
        assert_eq!(r.month, Some(6));
        assert!(r.artist.is_none());

        let r = parse("algo como Bad Bunny");
        assert_eq!(r.artist.as_deref(), Some("bad bunny"));

        let r = parse("sorpréndeme con algo nuevo");
        assert!(r.discover);

        let r = parse("música de los 80s para bailar");
        assert_eq!(r.decade, Some(1980));
        assert_eq!(r.mood, Some(Mood::Party));
        assert!(r.artist.is_none());

        let r = parse("mis favoritas");
        assert!(r.favorites);
        assert_eq!(parse("reguetón para la fiesta").genre, Some("reggaeton"));
    }

    #[test]
    fn reads_english_requests() {
        let r = parse("play something like Daft Punk");
        assert_eq!(r.artist.as_deref(), Some("daft punk"));
        assert_eq!(r.genre, None);
        let r = parse("sad songs from the 90s");
        assert_eq!(r.mood, Some(Mood::Sad));
        assert_eq!(r.decade, Some(1990));
    }

    #[test]
    fn months_are_found_in_the_last_year() {
        // June 2026, asked in October 2026.
        assert_eq!(month_range(6, 2026, 10), (1_780_272_000, 1_782_864_000));
        // November asked in October: last year's.
        let (start, _) = month_range(11, 2026, 10);
        assert_eq!(start, days_from_civil(2025, 11, 1) * 86_400);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    #[test]
    fn the_dj_talks_every_block() {
        let t = |id: &str| Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: sonora_common::TrackKind::Song,
            year: None,
        };
        let tracks: Vec<Track> = (0..12).map(|i| t(&i.to_string())).collect();
        let lines = lines_for(&tracks, &HashSet::new(), true);
        assert_eq!(lines.iter().map(|l| l.index).collect::<Vec<_>>(), [5, 10]);
        // A song new to the listener, named in the line.
        assert!(lines[0].text.contains("«5»"));
        // An old song the listener knows: the line says its year.
        let mut old = tracks.clone();
        old[5].year = Some(2009);
        let heard: HashSet<String> = old.iter().map(|t| t.video_id.clone()).collect();
        let lines = lines_for(&old, &heard, true);
        assert!(lines[0].text.contains("2009"), "{}", lines[0].text);
        assert!(!lines.iter().any(|l| l.text.contains('{')));
    }
}
