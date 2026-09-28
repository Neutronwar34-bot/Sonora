//! YouTube Data API v3 as a sync provider (docs/specs/sync.md, "YouTube
//! Data API v3"): OAuth for desktop apps (PKCE, loopback on any free port),
//! a daily quota estimated here and reset at midnight Pacific time. Reading
//! and writing use the official API; searching candidates does not (search
//! costs 100 units): it goes through the anonymous YouTube Music catalog.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::oauth::{self, Pkce, Tokens};
use crate::provider::{
    BoxFuture, MusicProvider, ProviderError, ProviderId, ProviderResult, QuotaStatus, RemoteKind,
    RemotePlaylist, RemoteTrack, TrackQuery,
};
use crate::ytm_provider::YtmProvider;

pub const AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const API: &str = "https://www.googleapis.com/youtube/v3";
pub const SCOPE: &str = "https://www.googleapis.com/auth/youtube";
/// Default daily quota of a Google Cloud project.
pub const DAILY_QUOTA: u32 = 10_000;

/// Cost in quota units (from the API's quota calculator).
pub mod cost {
    pub const LIST: u32 = 1;
    pub const INSERT: u32 = 50;
}

/// Consent URL. `access_type=offline` and `prompt=consent` so Google sends a
/// refresh token even when the user allowed Sonora before.
pub fn authorize_url(client_id: &str, pkce: &Pkce, state: &str, redirect_uri: &str) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", SCOPE)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", state)
        .finish();
    format!("{AUTHORIZE_URL}?{query}")
}

// -------------------------------------------------------------------- quota

/// Days since 1970-01-01 → (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (year, month, day) → days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Day of the month of the `n`-th Sunday of a month (n ≥ 1).
fn nth_sunday(year: i64, month: u32, n: u32) -> u32 {
    let first = days_from_civil(year, month, 1);
    // 1970-01-01 was a Thursday: (days + 4) % 7 == 0 is a Sunday.
    let weekday = (first + 4).rem_euclid(7) as u32;
    1 + (7 - weekday) % 7 + 7 * (n - 1)
}

/// UTC offset of US Pacific time at `unix` seconds (−7 h in summer, −8 h otherwise).
/// Summer time: second Sunday of March 2:00 local to first Sunday of November 2:00 local.
pub fn pacific_offset(unix: i64) -> i64 {
    let (year, _, _) = civil_from_days((unix - 8 * 3600).div_euclid(86_400));
    let start = days_from_civil(year, 3, nth_sunday(year, 3, 2)) * 86_400 + 10 * 3600; // 2:00 PST
    let end = days_from_civil(year, 11, nth_sunday(year, 11, 1)) * 86_400 + 9 * 3600; // 2:00 PDT
    if (start..end).contains(&unix) {
        -7 * 3600
    } else {
        -8 * 3600
    }
}

/// Pacific calendar day of `unix` (days since the epoch) and the next reset.
pub fn pacific_day(unix: i64) -> (i64, i64) {
    let day = (unix + pacific_offset(unix)).div_euclid(86_400);
    // Midnight of the next day in Pacific time, as a Unix timestamp.
    let next_local = (day + 1) * 86_400;
    let mut reset = next_local - pacific_offset(next_local + 8 * 3600);
    if reset <= unix {
        reset += 86_400;
    }
    (day, reset)
}

/// Quota used today, as estimated by Sonora (Google does not report it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaUse {
    /// Pacific day it counts for.
    pub day: i64,
    pub used: u32,
}

impl QuotaUse {
    /// Spends `units` if they fit in today's quota (a new day starts at zero).
    pub fn spend(&mut self, units: u32, now: i64) -> ProviderResult<()> {
        let (today, _) = pacific_day(now);
        if today != self.day {
            *self = Self {
                day: today,
                used: 0,
            };
        }
        if self.used + units > DAILY_QUOTA {
            return Err(ProviderError::QuotaExceeded);
        }
        self.used += units;
        Ok(())
    }

    pub fn status(&self, now: i64) -> QuotaStatus {
        let (today, resets_at) = pacific_day(now);
        QuotaStatus {
            used: if today == self.day { self.used } else { 0 },
            limit: DAILY_QUOTA,
            resets_at,
        }
    }
}

// ------------------------------------------------------------------ parsing

/// ISO 8601 durations as YouTube writes them (`PT1H2M3S`, `PT45S`, `P1DT2H`).
pub fn iso_duration_ms(text: &str) -> Option<u64> {
    let rest = text.strip_prefix('P')?;
    let (date, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut secs = 0u64;
    let mut take = |part: &str, units: &[(char, u64)]| -> Option<()> {
        let mut num = String::new();
        for c in part.chars() {
            if c.is_ascii_digit() {
                num.push(c);
            } else {
                let (_, mult) = units.iter().find(|(u, _)| *u == c)?;
                secs += num.parse::<u64>().ok()? * mult;
                num.clear();
            }
        }
        num.is_empty().then_some(())
    };
    take(date, &[('D', 86_400), ('W', 604_800)])?;
    take(time, &[('H', 3600), ('M', 60), ('S', 1)])?;
    Some(secs * 1000)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "T: Deserialize<'de>"))]
struct Page<T> {
    #[serde(default)]
    items: Vec<T>,
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Thumbs {
    high: Option<Thumb>,
    medium: Option<Thumb>,
    default: Option<Thumb>,
}

#[derive(Debug, Deserialize)]
struct Thumb {
    url: String,
}

impl Thumbs {
    fn best(self) -> Option<String> {
        self.high.or(self.medium).or(self.default).map(|t| t.url)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistSnippet {
    title: String,
    description: Option<String>,
    channel_title: Option<String>,
    thumbnails: Option<Thumbs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CountDetails {
    item_count: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiPlaylist {
    id: String,
    snippet: PlaylistSnippet,
    content_details: Option<CountDetails>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemSnippet {
    title: String,
    video_owner_channel_title: Option<String>,
    thumbnails: Option<Thumbs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemDetails {
    video_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiItem {
    snippet: ItemSnippet,
    content_details: ItemDetails,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoDetails {
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiVideo {
    id: String,
    content_details: Option<VideoDetails>,
}

#[derive(Debug, Deserialize)]
struct Created {
    id: String,
}

fn parse_err(e: serde_json::Error) -> ProviderError {
    ProviderError::Other(format!("unexpected YouTube answer: {e}"))
}

fn parse_playlists(body: &str) -> ProviderResult<(Vec<RemotePlaylist>, Option<String>)> {
    let page: Page<ApiPlaylist> = serde_json::from_str(body).map_err(parse_err)?;
    let lists = page
        .items
        .into_iter()
        .map(|p| RemotePlaylist {
            id: p.id,
            title: p.snippet.title,
            description: p.snippet.description.filter(|d| !d.is_empty()),
            track_count: p.content_details.and_then(|c| c.item_count),
            thumbnail: p.snippet.thumbnails.and_then(Thumbs::best),
            owner: p.snippet.channel_title,
        })
        .collect();
    Ok((lists, page.next_page_token))
}

/// Channel names of "Topic" channels are the artist.
fn channel_artist(channel: &str) -> String {
    channel
        .strip_suffix(" - Topic")
        .unwrap_or(channel)
        .trim()
        .to_owned()
}

fn parse_items(body: &str) -> ProviderResult<(Vec<RemoteTrack>, Option<String>)> {
    let page: Page<ApiItem> = serde_json::from_str(body).map_err(parse_err)?;
    let tracks = page
        .items
        .into_iter()
        // Deleted and private videos keep their slot with these titles.
        .filter(|i| !matches!(i.snippet.title.as_str(), "Deleted video" | "Private video"))
        .map(|i| RemoteTrack {
            id: i.content_details.video_id,
            title: i.snippet.title,
            artists: i
                .snippet
                .video_owner_channel_title
                .as_deref()
                .map(channel_artist)
                .into_iter()
                .collect(),
            album: None,
            duration_ms: None,
            isrc: None,
            kind: RemoteKind::Video,
            thumbnail: i.snippet.thumbnails.and_then(Thumbs::best),
        })
        .collect();
    Ok((tracks, page.next_page_token))
}

fn parse_durations(body: &str) -> ProviderResult<Vec<(String, u64)>> {
    let page: Page<ApiVideo> = serde_json::from_str(body).map_err(parse_err)?;
    Ok(page
        .items
        .into_iter()
        .filter_map(|v| {
            let ms = iso_duration_ms(v.content_details?.duration.as_deref()?)?;
            Some((v.id, ms))
        })
        .collect())
}

/// `quotaExceeded` (403) or `rateLimitExceeded` in an error answer.
fn quota_error(body: &str) -> bool {
    body.contains("quotaExceeded") || body.contains("dailyLimitExceeded")
}

// ------------------------------------------------------------------- client

pub type TokenSink = Arc<dyn Fn(&Tokens) + Send + Sync>;
pub type QuotaSink = Arc<dyn Fn(&QuotaUse) + Send + Sync>;

pub struct YoutubeApiProvider {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    tokens: Mutex<Tokens>,
    on_tokens: TokenSink,
    quota: Mutex<QuotaUse>,
    on_quota: QuotaSink,
    /// Candidate search without quota.
    search: YtmProvider,
}

enum Body {
    None,
    Json(serde_json::Value),
}

pub struct YoutubeApiConfig {
    pub client_id: String,
    pub client_secret: String,
    pub tokens: Tokens,
    pub on_tokens: TokenSink,
    pub quota: QuotaUse,
    pub on_quota: QuotaSink,
}

impl YoutubeApiProvider {
    pub fn new(http: reqwest::Client, config: YoutubeApiConfig, search: YtmProvider) -> Self {
        Self {
            http,
            client_id: config.client_id,
            client_secret: config.client_secret,
            tokens: Mutex::new(config.tokens),
            on_tokens: config.on_tokens,
            quota: Mutex::new(config.quota),
            on_quota: config.on_quota,
            search,
        }
    }

    fn now() -> i64 {
        sonora_common::cache::unix_now()
    }

    fn spend(&self, units: u32) -> ProviderResult<()> {
        let mut q = self
            .quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        q.spend(units, Self::now())?;
        (self.on_quota)(&q);
        Ok(())
    }

    /// Google said the quota is gone: count it as used up until the reset.
    fn exhaust(&self) {
        let mut q = self
            .quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (day, _) = pacific_day(Self::now());
        *q = QuotaUse {
            day,
            used: DAILY_QUOTA,
        };
        (self.on_quota)(&q);
    }

    async fn access_token(&self) -> ProviderResult<String> {
        let current = self
            .tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if !current.stale(Self::now()) {
            return Ok(current.access_token);
        }
        let refresh_token = current.refresh_token.ok_or(ProviderError::NotSignedIn)?;
        let client = oauth::Client {
            token_url: TOKEN_URL,
            id: &self.client_id,
            secret: Some(&self.client_secret),
        };
        let fresh = oauth::refresh(&self.http, client, &refresh_token).await?;
        (self.on_tokens)(&fresh);
        let access = fresh.access_token.clone();
        *self
            .tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = fresh;
        Ok(access)
    }

    async fn call(
        &self,
        method: reqwest::Method,
        url: &str,
        units: u32,
        body: Body,
    ) -> ProviderResult<String> {
        self.spend(units)?;
        let token = self.access_token().await?;
        let mut req = self.http.request(method, url).bearer_auth(token);
        if let Body::Json(v) = body {
            req = req.json(&v);
        }
        let res = req
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let status = res.status().as_u16();
        let text = res
            .text()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        match status {
            200..=299 => Ok(text),
            401 => Err(ProviderError::NotSignedIn),
            403 if quota_error(&text) => {
                self.exhaust();
                Err(ProviderError::QuotaExceeded)
            }
            403 => Err(ProviderError::Forbidden(text)),
            429 => Err(ProviderError::RateLimited(60)),
            s => Err(ProviderError::Other(format!("YouTube HTTP {s}"))),
        }
    }

    /// Fills in durations with `videos.list` (1 unit per 50 videos).
    async fn add_durations(&self, tracks: &mut [RemoteTrack]) -> ProviderResult<()> {
        for chunk in tracks.chunks_mut(50) {
            let ids: Vec<&str> = chunk.iter().map(|t| t.id.as_str()).collect();
            let url = format!(
                "{API}/videos?part=contentDetails&maxResults=50&id={}",
                ids.join(",")
            );
            let found = parse_durations(
                &self
                    .call(reqwest::Method::GET, &url, cost::LIST, Body::None)
                    .await?,
            )?;
            for t in chunk.iter_mut() {
                t.duration_ms = found.iter().find(|(id, _)| *id == t.id).map(|(_, ms)| *ms);
            }
        }
        Ok(())
    }
}

impl MusicProvider for YoutubeApiProvider {
    fn id(&self) -> ProviderId {
        ProviderId::YoutubeDataApi
    }

    fn list_playlists(&self) -> BoxFuture<'_, ProviderResult<Vec<RemotePlaylist>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut url =
                    format!("{API}/playlists?part=snippet,contentDetails&mine=true&maxResults=50");
                if let Some(t) = &token {
                    url.push_str(&format!("&pageToken={t}"));
                }
                let (lists, next) = parse_playlists(
                    &self
                        .call(reqwest::Method::GET, &url, cost::LIST, Body::None)
                        .await?,
                )?;
                out.extend(lists);
                match next {
                    Some(t) => token = Some(t),
                    None => return Ok(out),
                }
            }
        })
    }

    fn get_playlist_tracks<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut url = format!(
                    "{API}/playlistItems?part=snippet,contentDetails&maxResults=50&playlistId={id}"
                );
                if let Some(t) = &token {
                    url.push_str(&format!("&pageToken={t}"));
                }
                let (tracks, next) = parse_items(
                    &self
                        .call(reqwest::Method::GET, &url, cost::LIST, Body::None)
                        .await?,
                )?;
                out.extend(tracks);
                match next {
                    Some(t) => token = Some(t),
                    None => break,
                }
            }
            self.add_durations(&mut out).await?;
            Ok(out)
        })
    }

    fn search_tracks<'a>(
        &'a self,
        query: &'a TrackQuery,
        limit: usize,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        // `search.list` costs 100 units: YouTube Music finds the same videos for free.
        self.search.search_tracks(query, limit)
    }

    fn create_playlist<'a>(
        &'a self,
        name: &'a str,
        description: &'a str,
        public: bool,
    ) -> BoxFuture<'a, ProviderResult<String>> {
        Box::pin(async move {
            let body = json!({
                "snippet": { "title": name, "description": description },
                "status": { "privacyStatus": if public { "public" } else { "private" } },
            });
            let answer = self
                .call(
                    reqwest::Method::POST,
                    &format!("{API}/playlists?part=snippet,status"),
                    cost::INSERT,
                    Body::Json(body),
                )
                .await?;
            Ok(serde_json::from_str::<Created>(&answer)
                .map_err(parse_err)?
                .id)
        })
    }

    fn add_tracks<'a>(
        &'a self,
        playlist_id: &'a str,
        ids: &'a [String],
    ) -> BoxFuture<'a, ProviderResult<()>> {
        Box::pin(async move {
            // One insert per video: the API has no batch insert.
            for id in ids {
                let body = json!({
                    "snippet": {
                        "playlistId": playlist_id,
                        "resourceId": { "kind": "youtube#video", "videoId": id },
                    }
                });
                self.call(
                    reqwest::Method::POST,
                    &format!("{API}/playlistItems?part=snippet"),
                    cost::INSERT,
                    Body::Json(body),
                )
                .await?;
            }
            Ok(())
        })
    }

    fn quota(&self) -> Option<QuotaStatus> {
        Some(
            self.quota
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .status(Self::now()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unix seconds of a UTC date and time.
    fn utc(y: i64, m: u32, d: u32, h: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600
    }

    #[test]
    fn calendar_round_trips() {
        for days in [-1_000_000, -1, 0, 1, 19_000, 20_725, 1_000_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2026: DST from 8 March to 1 November.
        assert_eq!(nth_sunday(2026, 3, 2), 8);
        assert_eq!(nth_sunday(2026, 11, 1), 1);
    }

    #[test]
    fn pacific_time_follows_daylight_saving() {
        assert_eq!(pacific_offset(utc(2026, 1, 15, 12)), -8 * 3600);
        assert_eq!(pacific_offset(utc(2026, 7, 15, 12)), -7 * 3600);
        // 8 March 2026: 2:00 PST is 10:00 UTC.
        assert_eq!(pacific_offset(utc(2026, 3, 8, 9)), -8 * 3600);
        assert_eq!(pacific_offset(utc(2026, 3, 8, 11)), -7 * 3600);
        // 1 November 2026: 2:00 PDT is 9:00 UTC.
        assert_eq!(pacific_offset(utc(2026, 11, 1, 8)), -7 * 3600);
        assert_eq!(pacific_offset(utc(2026, 11, 1, 10)), -8 * 3600);
    }

    #[test]
    fn quota_resets_at_pacific_midnight() {
        // 28 Sep 2026 06:00 UTC is 27 Sep 23:00 PDT; the reset is at 07:00 UTC.
        let late = utc(2026, 9, 28, 6);
        let (day, reset) = pacific_day(late);
        assert_eq!(reset, utc(2026, 9, 28, 7));
        let (next_day, _) = pacific_day(utc(2026, 9, 28, 7));
        assert_eq!(next_day, day + 1);
        // In winter the reset is at 08:00 UTC.
        assert_eq!(pacific_day(utc(2026, 12, 1, 12)).1, utc(2026, 12, 2, 8));

        let mut q = QuotaUse { day, used: 9_960 };
        q.spend(cost::LIST, late).unwrap();
        assert!(matches!(
            q.spend(cost::INSERT, late),
            Err(ProviderError::QuotaExceeded)
        ));
        assert_eq!(q.status(late).used, 9_961);
        // After the reset the day starts over.
        q.spend(cost::INSERT, utc(2026, 9, 28, 7)).unwrap();
        assert_eq!(q.used, 50);
        assert_eq!(q.status(utc(2026, 9, 28, 8)).resets_at, utc(2026, 9, 29, 7));
    }

    #[test]
    fn iso_durations() {
        assert_eq!(iso_duration_ms("PT3M45S"), Some(225_000));
        assert_eq!(iso_duration_ms("PT1H2M3S"), Some(3_723_000));
        assert_eq!(iso_duration_ms("PT45S"), Some(45_000));
        assert_eq!(iso_duration_ms("P1DT1S"), Some(86_401_000));
        assert_eq!(iso_duration_ms("P0D"), Some(0));
        assert_eq!(iso_duration_ms("3:45"), None);
        assert_eq!(iso_duration_ms("PT3X"), None);
    }

    #[test]
    fn api_answers_are_read() {
        let lists = r#"{"items":[{"id":"PL1","snippet":{"title":"Mix","description":"",
            "channelTitle":"Yo","thumbnails":{"medium":{"url":"https://i/m.jpg"}}},
            "contentDetails":{"itemCount":12}}],"nextPageToken":"N2"}"#;
        let (lists, next) = parse_playlists(lists).unwrap();
        assert_eq!(lists[0].track_count, Some(12));
        assert_eq!(lists[0].thumbnail.as_deref(), Some("https://i/m.jpg"));
        assert_eq!(lists[0].description, None);
        assert_eq!(next.as_deref(), Some("N2"));

        let items = r#"{"items":[
            {"snippet":{"title":"Blinding Lights","videoOwnerChannelTitle":"The Weeknd - Topic"},
             "contentDetails":{"videoId":"v1"}},
            {"snippet":{"title":"Deleted video"},"contentDetails":{"videoId":"v2"}}
          ]}"#;
        let (tracks, next) = parse_items(items).unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].artists, ["The Weeknd"]);
        assert!(next.is_none());

        let videos = r#"{"items":[{"id":"v1","contentDetails":{"duration":"PT3M20S"}}]}"#;
        assert_eq!(
            parse_durations(videos).unwrap(),
            [("v1".to_owned(), 200_000)]
        );
        assert!(quota_error(
            r#"{"error":{"errors":[{"reason":"quotaExceeded"}]}}"#
        ));
    }

    #[test]
    fn consent_url_asks_for_a_refresh_token() {
        let pkce = Pkce::from_verifier("v".repeat(50));
        let url = authorize_url("CID", &pkce, "st", "http://127.0.0.1:5555/");
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(q["access_type"], "offline");
        assert_eq!(q["prompt"], "consent");
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:5555/");
        assert_eq!(q["scope"], SCOPE);
    }
}
