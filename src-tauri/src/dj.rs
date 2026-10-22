//! Sonora's DJ (T5.8): Spotify's DJ can't be brought over, so Sonora has its
//! own. The listener asks in plain words ("algo tranquilo", "rock de los
//! 2000", "lo que escuchaba en junio", "algo como Bad Bunny", "sorpréndeme");
//! the request is read with simple rules (no AI service, nothing paid) and
//! answered with a set of songs and what the DJ says between blocks.

use std::collections::HashSet;

use serde::Serialize;
use sonora_common::cache::unix_now;
use sonora_common::{ShelfItem, Track, TrackKind, WatchSeed};
use sonora_library::{app_state, mixes, taste};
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
    /// A year or a range of years ("del 2016", "de 2015 a 2020").
    pub years: Option<(i64, i64)>,
    /// The first artist named (kept for the title).
    pub artist: Option<String>,
    /// Every artist named ("como Morat y Sebastián Yatra").
    pub artists: Vec<String>,
    /// 1–12.
    pub month: Option<u32>,
    pub discover: bool,
    /// Only songs the listener never played ("que no he escuchado").
    pub only_new: bool,
    pub favorites: bool,
    /// "Más como esta": built from the song playing.
    pub like_current: bool,
    /// "sin reguetón", "nada de Bad Bunny".
    pub exclude_genres: Vec<&'static str>,
    pub exclude_artists: Vec<String>,
    /// "20 canciones", "una hora".
    pub count: Option<usize>,
    /// Some(true): in English; Some(false): in Spanish.
    pub english: Option<bool>,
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

/// Phrases that leave something out: "sin X", "nada de X", "without X".
const EXCLUDE_KEYS: &[&str] = &[
    " sin ",
    " nada de ",
    " no quiero ",
    " excepto ",
    " menos ",
    " without ",
    " except ",
    " no ",
];

/// How many songs a request asks for ("20 canciones", "una hora").
fn count_in(t: &str) -> Option<usize> {
    for (words, n) in [
        (&["media hora", "half an hour", "half hour"][..], 8),
        (&["dos horas", "2 horas", "two hours", "2 hours"][..], 30),
        (
            &["una hora", "1 hora", "an hour", "one hour", "1 hour"][..],
            15,
        ),
    ] {
        if has(t, words) {
            return Some(n);
        }
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    words.windows(2).find_map(|w| {
        let n: usize = w[0].parse().ok()?;
        ["canciones", "songs", "temas", "tracks", "canción"]
            .iter()
            .any(|k| w[1].starts_with(k))
            .then_some(n.clamp(5, 100))
    })
}

/// Splits "morat y sebastián yatra, feid" into names.
fn names_in(text: &str) -> Vec<String> {
    text.split([',', '&', '+'])
        .flat_map(|p| p.split(" y "))
        .flat_map(|p| p.split(" and "))
        .flat_map(|p| p.split(" o "))
        .map(|p| p.trim().trim_end_matches(['.', '!', '?']).trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Takes the exclusions out of the text: what follows "sin", "nada de"…
/// up to the next comma or connector. Returns the text without them.
fn take_exclusions(t: &str, r: &mut Request) -> String {
    let mut clean = t.to_owned();
    for key in EXCLUDE_KEYS {
        while let Some(pos) = clean.find(key) {
            let start = pos + key.len();
            let rest = &clean[start..];
            let end = rest
                .find([',', '.', '!', '?', ';'])
                .or_else(|| rest.find(" para "))
                .or_else(|| rest.find(" con "))
                .or_else(|| rest.find(" pero "))
                .unwrap_or(rest.len());
            let phrase = rest[..end].trim().to_owned();
            // "que no conozca", "no he escuchado": what the listener doesn't
            // know yet (read as "only new"), not something left out.
            let first = phrase.split_whitespace().next().unwrap_or("");
            let not_an_exclusion = first.starts_with("escuch")
                || [
                    "conozca", "conozco", "conozcas", "he", "haya", "hayas", "tenga", "tengo",
                    "oído", "oido", "sepa", "know", "heard", "have",
                ]
                .contains(&first);
            if not_an_exclusion {
                clean.replace_range(pos..start + end, " ");
                continue;
            }
            for name in names_in(&phrase) {
                match genre_in(&format!(" {name} ")) {
                    Some(g) => {
                        if !r.exclude_genres.contains(&g) {
                            r.exclude_genres.push(g);
                        }
                    }
                    // "no quiero tristes", "sin canciones lentas": moods are not artists.
                    None if name.split_whitespace().count() <= 4
                        && !has(
                            &format!(" {name} "),
                            &[" canci", " música", " musica", " algo"],
                        ) =>
                    {
                        r.exclude_artists.push(name);
                    }
                    None => {}
                }
            }
            clean.replace_range(pos..start + end, " ");
        }
    }
    clean
}

/// Reads a request in Spanish or English.
pub fn parse(text: &str) -> Request {
    let mut r = Request::default();
    let raw = format!(" {} ", text.to_lowercase());
    r.count = count_in(&raw);
    // "20 canciones" is a count, not the 2020s.
    let raw: String = {
        let words: Vec<&str> = raw.split_whitespace().collect();
        let mut kept = Vec::new();
        let mut skip = false;
        for (i, w) in words.iter().enumerate() {
            if skip {
                skip = false;
                continue;
            }
            let count_word = w.parse::<usize>().is_ok()
                && words.get(i + 1).is_some_and(|n| {
                    ["canciones", "songs", "temas", "tracks", "canción"]
                        .iter()
                        .any(|k| n.starts_with(k))
                });
            if count_word {
                skip = true;
            } else {
                kept.push(*w);
            }
        }
        format!(" {} ", kept.join(" "))
    };
    r.english = if has(&raw, &["en inglés", "en ingles", "in english"]) {
        Some(true)
    } else if has(&raw, &["en español", "en espanol", "in spanish"]) {
        Some(false)
    } else {
        None
    };
    r.like_current = has(
        &raw,
        &[
            "como esta",
            "como la que suena",
            "como lo que suena",
            "parecido a esta",
            "parecida a esta",
            "más así",
            "mas asi",
            "like this",
            "more like this",
        ],
    );
    r.only_new = has(
        &raw,
        &[
            "no he escuchado",
            "no he oído",
            "no he oido",
            "nunca he escuchado",
            "no conozco",
            "no conozca",
            "no haya escuchado",
            "no tenga",
            "don't know",
            "haven't heard",
            "never heard",
            "solo nuevas",
            "solo nuevo",
        ],
    );
    let t = take_exclusions(&raw, &mut r);
    let t = t.as_str();
    let mood = if has(
        t,
        &[
            "tranquil", "relaj", "chill", "calm", "suave", "dormir", "sleep", "relax",
        ],
    ) {
        Some(Mood::Chill)
    } else if has(
        t,
        &[
            "fiesta", "bailar", "party", "dance", "animad", "prender", "perreo", "rumba",
        ],
    ) {
        Some(Mood::Party)
    } else if has(
        t,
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
        t,
        &["concentr", "estudi", "focus", "study", "trabajar", "work "],
    ) {
        Some(Mood::Focus)
    } else if has(
        t,
        &["gym", "entren", "ejercicio", "workout", "correr", "running"],
    ) {
        Some(Mood::Workout)
    } else if has(t, &["romant", "amor", "love", "enamor"]) {
        Some(Mood::Romantic)
    } else {
        None
    };
    r.mood = mood;
    // Genres by their tag keywords, plus common Spanish names.
    r.genre = genre_in(t).filter(|g| !r.exclude_genres.contains(g));
    // Decades ("2000s", "los 2000", "80s", "de los 90") and years ("del
    // 2016", "de 2015 a 2020"): a round year alone is a decade.
    let mut years: Vec<i64> = Vec::new();
    for word in t.split(|c: char| !c.is_ascii_alphanumeric()) {
        let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
        match digits.len() {
            4 => {
                if let Ok(y) = digits.parse::<i64>()
                    && (1950..=2030).contains(&y)
                {
                    years.push(y);
                }
            }
            2 if r.decade.is_none() => {
                r.decade = digits
                    .parse::<i64>()
                    .ok()
                    .filter(|y| y % 10 == 0)
                    .map(|y| if y >= 50 { 1900 + y } else { 2000 + y });
            }
            _ => {}
        }
    }
    match years.as_slice() {
        [y] if y % 10 == 0 && !has(t, &[" del ", " en el ", " año ", " in "]) => {
            r.decade = Some(*y)
        }
        [y] => r.years = Some((*y, *y)),
        [a, b, ..] => r.years = Some(((*a).min(*b), (*a).max(*b))),
        [] => {}
    }
    if r.years.is_some() {
        r.decade = None;
    }
    r.month = MONTHS
        .iter()
        .find(|(name, _)| t.contains(&format!(" {name}")))
        .map(|(_, m)| *m);
    r.discover = r.only_new
        || has(
            t,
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
        t,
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
            if !generic && !r.like_current {
                // A genre word inside the artist's name ("Daft Punk") is not
                // a genre request.
                r.genre =
                    genre_in(&t.replacen(&name, " ", 1)).filter(|g| !r.exclude_genres.contains(g));
                // Mood words after the name are not part of it.
                let names: Vec<String> = names_in(&name)
                    .into_iter()
                    .map(|n| {
                        n.split(" para ")
                            .next()
                            .unwrap_or(&n)
                            .split(" pero ")
                            .next()
                            .unwrap_or(&n)
                            .trim()
                            .to_owned()
                    })
                    .filter(|n| !n.is_empty())
                    .take(4)
                    .collect();
                r.artist = names.first().cloned();
                r.artists = names;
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

/// Songs the listener already knows: heard in Sonora, liked or in their own
/// playlists. By id and by title and artist too: the same song often comes
/// back as another upload (official video, lyric video, topic channel), and
/// "something new" must not bring what they already have.
struct Familiar {
    ids: HashSet<String>,
    keys: HashSet<String>,
}

pub(crate) fn song_key(title: &str, artist: &str) -> String {
    use sonora_sync::matcher;
    let artist = artist.split(',').next().unwrap_or("").trim();
    let title = matcher::strip_artist_prefix(title, &[artist.to_owned()]);
    format!(
        "{}|{}",
        matcher::fold(&matcher::normalize_title(title).title),
        matcher::fold(artist)
    )
}

impl Familiar {
    /// `owned`: (id, title, artist names) of liked and playlist songs.
    fn new(mut ids: HashSet<String>, owned: &[(String, String, String)]) -> Self {
        let keys = owned
            .iter()
            .map(|(_, title, artists)| song_key(title, artists))
            .collect();
        ids.extend(owned.iter().map(|(id, _, _)| id.clone()));
        Self { ids, keys }
    }

    fn knows(&self, t: &Track) -> bool {
        self.ids.contains(&t.video_id) || self.keys.contains(&song_key(&t.title, &first_artist(t)))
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

/// The listener's local clock (sent by the page: Rust has no time zone),
/// and the song playing ("más como esta").
#[derive(Debug, Clone, serde::Deserialize, Type)]
pub struct LocalNow {
    pub year: i32,
    pub month: u32,
    pub hour: u32,
    #[serde(default)]
    pub current: Option<String>,
}

/// Songs of the last sessions (app_state): a new session avoids them, so
/// asking twice never brings the same set.
const RECENT_KEY: &str = "dj.recent";
const RECENT_MAX: usize = 400;

/// A small random source (xorshift), seeded from the clock: every session
/// picks differently.
struct Dice(u64);

impl Dice {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9);
        Self(nanos | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }

    /// `n` items of `items`, each picked with a chance by its weight.
    fn weighted<T: Clone>(&mut self, items: &[(T, f64)], n: usize) -> Vec<T> {
        let mut pool: Vec<(T, f64)> = items.to_vec();
        let mut out = Vec::new();
        while out.len() < n && !pool.is_empty() {
            let total: f64 = pool.iter().map(|(_, w)| w.max(0.01)).sum();
            let mut at = (self.next() % 1_000_000) as f64 / 1_000_000.0 * total;
            let mut pick = pool.len() - 1;
            for (k, (_, w)) in pool.iter().enumerate() {
                at -= w.max(0.01);
                if at <= 0.0 {
                    pick = k;
                    break;
                }
            }
            out.push(pool.remove(pick).0);
        }
        out
    }
}

/// A search with a varied ending (and the language asked for), so two
/// sessions don't run the same searches.
fn vary(dice: &mut Dice, lang: &str, base: &str) -> String {
    const FLAVOR: [&str; 5] = ["hits", "mix", "best songs", "playlist", "top songs"];
    let f = FLAVOR[(dice.next() % FLAVOR.len() as u64) as usize];
    format!("{base} {f}{lang}")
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
    let size = req.count.unwrap_or(SET_SIZE);
    let mut dice = Dice::new();
    let (artists, tags, heard, owned, recent, hidden) = db.read(move |c| {
        let recent: Vec<String> = app_state::get(c, RECENT_KEY)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok((
            taste::artist_affinity(c, now)?,
            taste::all_tags(c)?,
            mixes::heard_track_ids(c)?,
            taste::owned_songs(c)?,
            recent,
            sonora_library::hidden::get(c)?,
        ))
    })?;
    let familiar = Familiar::new(heard, &owned);
    let recent_set: HashSet<String> = recent.iter().cloned().collect();
    // The listener's main genre, unless they left it out ("sin reguetón").
    let top_genre = taste::genre_weights(&artists, &tags)
        .into_iter()
        .map(|(g, _)| g)
        .find(|g| !req.exclude_genres.contains(g));
    // Search words: language, and a varied ending so searches differ.
    let lang = match req.english {
        Some(true) => " english",
        Some(false) => " en español",
        None => "",
    };

    let mut known: Vec<Track> = Vec::new();
    let mut fresh: Vec<Track> = Vec::new();
    let mut title_parts: Vec<String> = Vec::new();

    if req.like_current {
        title_parts.push(if es {
            "Más como esta".into()
        } else {
            "More like this".into()
        });
        if let Some(id) = &local.current {
            fresh.extend(radio(&ytm, id).await);
        }
    }
    if !req.artists.is_empty() {
        title_parts.push(if es {
            format!("Como {}", req.artists.join(" y "))
        } else {
            format!("Like {}", req.artists.join(" and "))
        });
    }
    for name in &req.artists {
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
            // A different top song seeds the radio each time.
            let mut top = page.top_tracks.clone();
            dice.shuffle(&mut top);
            if let Some(seed) = top.first() {
                fresh.extend(radio(&ytm, &seed.video_id).await);
            }
            known.extend(top.into_iter().take(4));
        } else {
            fresh.extend(search_songs(&ytm, name, 20).await);
        }
    }
    if let Some(month) = req.month {
        let (from, to) = month_range(month, local.year, local.month);
        let got = db.read(move |c| taste::played_between(c, from, to, SET_SIZE * 2))?;
        title_parts.push(if es {
            format!("Lo que escuchabas en {}", month_name(month, true))
        } else {
            format!("What you played in {}", month_name(month, false))
        });
        known.extend(got);
    }
    if let Some((from, to)) = req.years {
        title_parts.push(if from == to {
            if es {
                format!("Del {from}")
            } else {
                format!("From {from}")
            }
        } else if es {
            format!("De {from} a {to}")
        } else {
            format!("{from} to {to}")
        });
        let genre = req.genre.or(top_genre).map(genre_query).unwrap_or("");
        let span = (to - from).max(0) as u64 + 1;
        for _ in 0..span.min(3) {
            let y = from + (dice.next() % span) as i64;
            fresh.extend(
                search_songs(&ytm, &vary(&mut dice, lang, &format!("{genre} {y}")), 25)
                    .await
                    .into_iter()
                    .filter(|t| t.year.is_none_or(|ty| (from..=to).contains(&i64::from(ty)))),
            );
        }
    }
    if let Some(decade) = req.decade {
        title_parts.push(if es {
            format!("Los {decade}s")
        } else {
            format!("The {decade}s")
        });
        let mut got = db.read(move |c| taste::decade_tracks(c, decade, 40))?;
        dice.shuffle(&mut got);
        if let Some(seed) = got.first() {
            fresh.extend(
                radio(&ytm, &seed.video_id)
                    .await
                    .into_iter()
                    .filter(|t| t.year.is_none_or(|y| (i64::from(y) / 10) * 10 == decade)),
            );
        }
        if got.len() < 10 {
            let genre = req.genre.or(top_genre).map(genre_query).unwrap_or("");
            fresh.extend(
                search_songs(
                    &ytm,
                    &vary(&mut dice, lang, &format!("{genre} {decade}s")),
                    25,
                )
                .await,
            );
        }
        known.extend(got);
    }
    if let Some(genre) = req.genre {
        title_parts.push(genre_title(genre, es));
        let mut ids: Vec<String> = taste::artists_of_genre(genre, &artists, &tags)
            .into_iter()
            .take(16)
            .map(|a| a.id.clone())
            .collect();
        dice.shuffle(&mut ids);
        ids.truncate(8);
        let mut got = db.read(move |c| taste::known_tracks_by(c, &ids, 30))?;
        dice.shuffle(&mut got);
        for seed in got.iter().take(2) {
            fresh.extend(radio(&ytm, &seed.video_id).await);
        }
        if got.len() < 10 {
            fresh.extend(search_songs(&ytm, &vary(&mut dice, lang, genre_query(genre)), 25).await);
        }
        known.extend(got);
    }
    if let Some(mood) = req.mood {
        title_parts.push(words.mood(mood).to_owned());
        let genre = req.genre.or(top_genre).map(genre_query).unwrap_or("");
        fresh.extend(
            search_songs(
                &ytm,
                &vary(
                    &mut dice,
                    lang,
                    &format!("{} {genre}", Words::mood_query(mood)),
                ),
                25,
            )
            .await,
        );
    }
    if req.favorites {
        title_parts.push(if es {
            "Tus favoritas".into()
        } else {
            "Your favorites".into()
        });
        let mut fav = db.read(|c| taste::favorite_tracks(c, SET_SIZE * 3))?;
        dice.shuffle(&mut fav);
        known.extend(fav);
    }
    if req.discover {
        title_parts.push(if es {
            "Algo nuevo".into()
        } else {
            "Something new".into()
        });
        let pool: Vec<(String, f64)> = artists
            .iter()
            .take(20)
            .map(|a| (a.id.clone(), a.score))
            .collect();
        for id in dice.weighted(&pool, 5) {
            // Artists known only by name (Spotify's most played that aren't
            // in the library yet) start from a search.
            let seeds = match id.strip_prefix("name:") {
                Some(_) => {
                    let name = artists
                        .iter()
                        .find(|a| a.id == id)
                        .map_or_else(String::new, |a| a.name.clone());
                    search_songs(&ytm, &name, 5).await
                }
                None => {
                    let ids = vec![id];
                    db.read(move |c| taste::known_tracks_by(c, &ids, 5))?
                }
            };
            if let Some(seed) = seeds.get((dice.next() % seeds.len().max(1) as u64) as usize) {
                fresh.extend(
                    radio(&ytm, &seed.video_id)
                        .await
                        .into_iter()
                        .filter(|t| !familiar.knows(t)),
                );
            }
        }
    }
    // Nothing understood (or nothing asked): the listener's own mix, from a
    // different handful of their artists each time.
    if known.is_empty() && fresh.is_empty() {
        title_parts.clear();
        title_parts.push(if es {
            "Para ti".into()
        } else {
            "For you".into()
        });
        let pool: Vec<(String, f64)> = artists
            .iter()
            .take(25)
            .map(|a| (a.id.clone(), a.score))
            .collect();
        let ids = dice.weighted(&pool, 6);
        let mut mine = db.read(move |c| taste::known_tracks_by(c, &ids, 40))?;
        dice.shuffle(&mut mine);
        for seed in mine.iter().take(3) {
            fresh.extend(radio(&ytm, &seed.video_id).await);
        }
        known = mine;
        if known.is_empty() && fresh.is_empty() {
            let q = if es {
                "éxitos del momento"
            } else {
                "top hits"
            };
            fresh = search_songs(&ytm, &vary(&mut dice, lang, q), 25).await;
        }
    }

    // What the listener left out, what they asked to be new, and what the
    // last sessions already played (unless that leaves too little).
    let excluded_artists: Vec<String> = req.exclude_artists.clone();
    let left_out = |t: &Track| {
        !hidden.keeps(t)
            || t.artists.iter().any(|a| {
                let name = a.name.to_lowercase();
                excluded_artists.iter().any(|x| name.contains(x.as_str()))
                    || a.id.as_ref().is_some_and(|id| {
                        tags.get(id)
                            .and_then(|tg| taste::main_genre(tg))
                            .is_some_and(|g| req.exclude_genres.contains(&g))
                    })
            })
    };
    let mut seen = HashSet::new();
    let mut known: Vec<Track> = known
        .into_iter()
        .filter(|t| !left_out(t) && seen.insert(t.video_id.clone()))
        .collect();
    let mut fresh: Vec<Track> = fresh
        .into_iter()
        .filter(|t| !left_out(t) && seen.insert(t.video_id.clone()))
        .collect();
    // Unless the listener asked for a genre, an artist or a language, new
    // songs stay near their taste (radios drift: a Hindi ballad after metal).
    if req.genre.is_none()
        && req.artist.is_none()
        && req.artists.is_empty()
        && req.english.is_none()
    {
        let fit = db.read(move |c| sonora_library::fit::TasteFit::load(c, now))?;
        fresh = fit.keep(fresh, size / 2);
    }
    // "Something new" brings songs, not uploads of them (covers, live
    // battles, fan videos), when there are enough.
    if req.discover && fresh.iter().filter(|t| t.kind == TrackKind::Song).count() >= size.min(15) {
        fresh.retain(|t| t.kind == TrackKind::Song);
    }
    if req.only_new {
        known.clear();
        fresh.retain(|t| !familiar.knows(t));
    }
    let not_recent = |v: &[Track]| {
        v.iter()
            .filter(|t| !recent_set.contains(&t.video_id))
            .count()
    };
    if not_recent(&known) + not_recent(&fresh) >= size.min(15) {
        known.retain(|t| !recent_set.contains(&t.video_id));
        fresh.retain(|t| !recent_set.contains(&t.video_id));
    }
    dice.shuffle(&mut fresh);
    let tracks = if req.discover {
        mixes::limit_runs(fresh.into_iter().chain(known).take(size).collect(), 2)
    } else {
        mixes::assemble_mix(&known, &fresh, size)
    };
    if tracks.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, "nothing found for that"));
    }
    // Remember this set so the next one brings other songs.
    let mut keep: Vec<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
    keep.extend(
        recent
            .into_iter()
            .filter(|id| !tracks.iter().any(|t| &t.video_id == id)),
    );
    keep.truncate(RECENT_MAX);
    if let Ok(json) = serde_json::to_string(&keep) {
        let _ = db
            .write(move |c| app_state::set(c, RECENT_KEY, &json))
            .await;
    }
    if !req.exclude_genres.is_empty() || !req.exclude_artists.is_empty() {
        let mut out: Vec<String> = req
            .exclude_genres
            .iter()
            .map(|g| genre_title(g, es))
            .collect();
        out.extend(req.exclude_artists.iter().cloned());
        title_parts.push(if es {
            format!("sin {}", out.join(" ni "))
        } else {
            format!("no {}", out.join(" or "))
        });
    }
    let title = title_parts.join(" · ");
    let intro = intro_for(&title, &tracks, local.hour, es);
    let lines = lines_for(&tracks, &familiar, es);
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
/// Whether a voice for Latin-script languages can read `s` (no Japanese,
/// Korean, Chinese, Cyrillic...).
fn latin(s: &str) -> bool {
    s.chars().all(|c| (c as u32) < 0x0250 || !c.is_alphabetic())
}

/// The title as the DJ can say it: the Latin part of "日本語 - English" or
/// "Título (日本語)", or `None` when there's no such part.
fn speakable(title: &str) -> Option<String> {
    if latin(title) {
        return Some(title.to_owned());
    }
    title
        .split(" - ")
        .chain(title.split(['(', ')', '[', ']', '-', '–', '/', '|']))
        .map(str::trim)
        .find(|part| !part.is_empty() && latin(part) && part.chars().any(char::is_alphabetic))
        .map(str::to_owned)
}

/// The `turn`-th wording of a kind of line, starting from a place that
/// changes with each set: consecutive lines of the same kind never repeat.
fn pick<'a>(seed: u64, turn: usize, options: &[&'a str]) -> &'a str {
    options[((seed % options.len() as u64) as usize + turn) % options.len()]
}

/// What the DJ says at the start of each block of songs: what kind of song
/// comes (new to the listener, an old one, one of theirs, the same artist
/// again), in several wordings, like a radio host instead of a template.
fn lines_for(tracks: &[Track], familiar: &Familiar, es: bool) -> Vec<DjLine> {
    let this_year = 1970 + unix_now() / (365 * 86_400 + 21_600);
    let mut out = Vec::new();
    let seed = tracks.first().map_or(0, |t| {
        t.video_id
            .bytes()
            .fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))
    });
    let mut turns: std::collections::HashMap<(bool, bool, bool), usize> =
        std::collections::HashMap::new();
    for (i, t) in tracks.iter().enumerate().skip(BLOCK).step_by(BLOCK) {
        let artist = first_artist(t);
        let title = &t.title;
        let new = !familiar.knows(t);
        let again = tracks[..i].iter().any(|p| first_artist(p) == artist);
        let old = t.year.filter(|y| this_year - i64::from(*y) >= 10);
        let turn = {
            let c = turns.entry((new, old.is_some(), again)).or_insert(0);
            *c += 1;
            *c - 1
        };
        let template = match (new, old, again, es) {
            (true, _, _, true) => pick(
                seed,
                turn,
                &[
                    "Algo que no has escuchado: «{t}» de {a}. Dime si te gusta.",
                    "Te traigo algo nuevo: {a}, con «{t}». Si te gusta, dale like y te pongo más así.",
                    "Primera vez por aquí para «{t}» de {a}. Creo que te va a gustar.",
                ],
            ),
            (true, _, _, false) => pick(
                seed,
                turn,
                &[
                    "Something you haven't heard: “{t}” by {a}. Let me know if you like it.",
                    "Here's something new: {a} with “{t}”. Like it and I'll play more like this.",
                    "First time for “{t}” by {a}. I think you'll like this one.",
                ],
            ),
            (false, Some(_), _, true) => pick(
                seed,
                turn,
                &[
                    "Volvemos a {y}: «{t}» de {a}.",
                    "Un clásico de {y} que sigue sonando bien: «{t}», de {a}.",
                    "Retrocedemos a {y} con {a} y «{t}».",
                ],
            ),
            (false, Some(_), _, false) => pick(
                seed,
                turn,
                &[
                    "Back to {y}: “{t}” by {a}.",
                    "A {y} classic that still hits: “{t}” by {a}.",
                    "Rewinding to {y} with {a} and “{t}”.",
                ],
            ),
            (false, None, true, true) => pick(
                seed,
                turn,
                &[
                    "Seguimos con {a}: «{t}».",
                    "Más de {a}, porque sé que te gusta: «{t}».",
                    "Otra de {a}: «{t}».",
                ],
            ),
            (false, None, true, false) => pick(
                seed,
                turn,
                &[
                    "More {a}: “{t}”.",
                    "Another one from {a}, because I know you like them: “{t}”.",
                    "Staying with {a}: “{t}”.",
                ],
            ),
            (false, None, false, true) => pick(
                seed,
                turn,
                &[
                    "Una de las tuyas: «{t}» de {a}.",
                    "No te muevas, que viene «{t}» de {a}.",
                    "Esta la tienes guardada: {a}, «{t}».",
                    "Sube el volumen para «{t}» de {a}.",
                ],
            ),
            (false, None, false, false) => pick(
                seed,
                turn,
                &[
                    "One of yours: “{t}” by {a}.",
                    "Stay right there, here's “{t}” by {a}.",
                    "You saved this one: {a}, “{t}”.",
                    "Turn it up for “{t}” by {a}.",
                ],
            ),
        };
        let year = old.map(|y| y.to_string()).unwrap_or_default();
        let said = speakable(title)
            .unwrap_or_else(|| if es { "esta canción" } else { "this song" }.to_owned());
        let text = template
            .replace(
                "«{t}»",
                if speakable(title).is_some() {
                    "«{t}»"
                } else {
                    "{t}"
                },
            )
            .replace(
                "“{t}”",
                if speakable(title).is_some() {
                    "“{t}”"
                } else {
                    "{t}"
                },
            )
            .replace("{t}", &said)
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

        let r = parse("ponme algo nuevo que no conozca");
        assert!(r.discover && r.only_new);
        assert!(r.exclude_artists.is_empty(), "{:?}", r.exclude_artists);
        let r = parse("rock sin heavy metal");
        assert!(!r.exclude_genres.is_empty() || !r.exclude_artists.is_empty());

        let r = parse("música de los 80s para bailar");
        assert_eq!(r.decade, Some(1980));
        assert_eq!(r.mood, Some(Mood::Party));
        assert!(r.artist.is_none());

        let r = parse("mis favoritas");
        assert!(r.favorites);
        assert_eq!(parse("reguetón para la fiesta").genre, Some("reggaeton"));
    }

    #[test]
    fn reads_detailed_requests() {
        let r = parse("algo como Morat y Sebastián Yatra para la noche");
        assert_eq!(
            r.artists,
            vec!["morat".to_owned(), "sebastián yatra".to_owned()]
        );
        assert_eq!(r.artist.as_deref(), Some("morat"));

        let r = parse("música para fiesta sin reguetón");
        assert_eq!(r.mood, Some(Mood::Party));
        assert_eq!(r.exclude_genres, vec!["reggaeton"]);
        assert_eq!(r.genre, None);

        let r = parse("rock en inglés del 2016, 20 canciones");
        assert_eq!(r.genre, Some("rock"));
        assert_eq!(r.years, Some((2016, 2016)));
        assert_eq!(r.decade, None);
        assert_eq!(r.count, Some(20));
        assert_eq!(r.english, Some(true));

        let r = parse("pop de 2015 a 2019, nada de Bad Bunny");
        assert_eq!(r.years, Some((2015, 2019)));
        assert_eq!(r.exclude_artists, vec!["bad bunny".to_owned()]);

        let r = parse("una hora de canciones que no he escuchado");
        assert_eq!(r.count, Some(15));
        assert!(r.only_new && r.discover);

        let r = parse("más como esta");
        assert!(r.like_current);
        assert!(r.artists.is_empty());
    }

    #[test]
    fn the_dice_mix_things_up() {
        let mut d = Dice(42);
        let mut v: Vec<u32> = (0..20).collect();
        d.shuffle(&mut v);
        assert_ne!(v, (0..20).collect::<Vec<_>>());
        let picks = d.weighted(&[("a", 1.0), ("b", 1.0), ("c", 1.0)], 2);
        assert_eq!(picks.len(), 2);
        assert_ne!(picks[0], picks[1]);
    }

    #[test]
    fn titles_are_said_in_letters_the_voice_can_read() {
        assert_eq!(speakable("Provenza").as_deref(), Some("Provenza"));
        assert_eq!(
            speakable("ドメスティックでバイオレンス - Domestic De Violence").as_deref(),
            Some("Domestic De Violence")
        );
        assert_eq!(
            speakable("汝、星のごとく - You, Like a Star").as_deref(),
            Some("You, Like a Star")
        );
        assert_eq!(speakable("透明軌道"), None);
        assert_eq!(
            speakable("Canción (ñandú)").as_deref(),
            Some("Canción (ñandú)")
        );
    }

    #[test]
    fn something_new_is_not_a_song_already_saved() {
        let owned = vec![(
            "spotify-id".to_owned(),
            "Tusa".to_owned(),
            "KAROL G, Nicki Minaj".to_owned(),
        )];
        let known = Familiar::new(HashSet::from(["heard1".to_owned()]), &owned);
        let song = |id: &str, title: &str, artist: &str| Track {
            video_id: id.into(),
            title: title.into(),
            artists: vec![sonora_common::ArtistRef {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: sonora_common::TrackKind::Song,
            year: None,
        };
        // Another upload of a liked song, a song heard here, a new one.
        assert!(known.knows(&song("v1", "KAROL G - TUSA (Official Video)", "Karol G")));
        assert!(known.knows(&song("heard1", "Otra", "Otro")));
        assert!(!known.knows(&song("v2", "Provenza", "Karol G")));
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
        let lines = lines_for(&tracks, &Familiar::new(HashSet::new(), &[]), true);
        assert_eq!(lines.iter().map(|l| l.index).collect::<Vec<_>>(), [5, 10]);
        // Two lines of the same kind in a row say it differently.
        assert_ne!(lines[0].text[..12], lines[1].text[..12]);
        // A song new to the listener, named in the line.
        assert!(lines[0].text.contains("«5»"));
        // An old song the listener knows: the line says its year.
        let mut old = tracks.clone();
        old[5].year = Some(2009);
        let heard: HashSet<String> = old.iter().map(|t| t.video_id.clone()).collect();
        let lines = lines_for(&old, &Familiar::new(heard, &[]), true);
        assert!(lines[0].text.contains("2009"), "{}", lines[0].text);
        assert!(!lines.iter().any(|l| l.text.contains('{')));
    }
}
