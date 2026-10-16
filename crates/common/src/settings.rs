//! User settings (see `docs/specs/settings.md`). Stored per section in the
//! `settings` table. Loading merges stored JSON over the defaults, so old
//! databases keep working when fields are added or become invalid.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Default)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub playback: PlaybackSettings,
    pub segments: SegmentSettings,
    pub downloads: DownloadSettings,
    pub storage: StorageSettings,
    pub library: LibrarySettings,
    pub region: RegionSettings,
    pub shortcuts: ShortcutSettings,
    pub equalizer: EqualizerSettings,
    pub accounts: AccountSettings,
}

/// Partial update: each present section replaces the stored one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Default)]
#[serde(default)]
pub struct SettingsPatch {
    pub appearance: Option<AppearanceSettings>,
    pub playback: Option<PlaybackSettings>,
    pub segments: Option<SegmentSettings>,
    pub downloads: Option<DownloadSettings>,
    pub storage: Option<StorageSettings>,
    pub library: Option<LibrarySettings>,
    pub region: Option<RegionSettings>,
    pub shortcuts: Option<ShortcutSettings>,
    pub equalizer: Option<EqualizerSettings>,
    pub accounts: Option<AccountSettings>,
}

impl Settings {
    /// Applies a patch and returns the names of the sections that changed.
    pub fn apply(&mut self, patch: SettingsPatch) -> Vec<&'static str> {
        let mut changed = Vec::new();
        macro_rules! merge {
            ($($field:ident),*) => {$(
                if let Some(v) = patch.$field {
                    if self.$field != v {
                        self.$field = v;
                        changed.push(stringify!($field));
                    }
                }
            )*};
        }
        merge!(
            appearance, playback, segments, downloads, storage, library, region, shortcuts,
            equalizer, accounts
        );
        changed
    }

    /// Serializes each section as `(name, json)` for per-section storage.
    pub fn to_sections(&self) -> Vec<(String, Value)> {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map.into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Builds settings from stored sections, merging each over its defaults.
    /// Unknown sections are ignored; a section that doesn't parse keeps its defaults.
    pub fn from_sections(stored: impl IntoIterator<Item = (String, Value)>) -> Self {
        let defaults = Self::default();
        let Ok(Value::Object(base)) = serde_json::to_value(&defaults) else {
            return defaults;
        };
        let mut accepted = base.clone();
        for (key, value) in stored {
            let Some(default_section) = base.get(&key) else {
                continue;
            };
            let mut merged = default_section.clone();
            merge_json(&mut merged, value);
            let mut candidate = base.clone();
            candidate.insert(key.clone(), merged.clone());
            if serde_json::from_value::<Self>(Value::Object(candidate)).is_ok() {
                accepted.insert(key, merged);
            }
        }
        serde_json::from_value(Value::Object(accepted)).unwrap_or(defaults)
    }
}

/// Deep-merges `patch` into `target`: objects merge key by key, anything else replaces.
fn merge_json(target: &mut Value, patch: Value) {
    match (target, patch) {
        (Value::Object(t), Value::Object(p)) => {
            for (k, v) in p {
                match t.get_mut(&k) {
                    Some(existing) => merge_json(existing, v),
                    None => {
                        t.insert(k, v);
                    }
                }
            }
        }
        (t, p) => *t = p,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the operating system language.
    #[default]
    System,
    Es,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum Animations {
    #[default]
    System,
    Reduced,
    Full,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AppearanceSettings {
    pub theme: String,
    pub theme_variant: Option<String>,
    pub reduced_effects: bool,
    pub language: Language,
    /// Interface scale in percent (90–130).
    pub ui_scale: u16,
    pub animations: Animations,
    /// Closing the window keeps Sonora playing in the notification area.
    #[serde(default = "yes")]
    pub close_to_tray: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: "neo".into(),
            theme_variant: None,
            reduced_effects: false,
            language: Language::System,
            ui_scale: 100,
            animations: Animations::System,
            close_to_tray: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum Normalization {
    #[default]
    Off,
    Track,
    Album,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum StreamingQuality {
    #[default]
    Auto,
    High,
    Saver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlaybackSettings {
    /// Crossfade length in seconds (0–12).
    pub crossfade_secs: u8,
    pub gapless: bool,
    pub normalization: Normalization,
    /// Target loudness in LUFS.
    #[specta(type = specta_typescript::Number)]
    pub normalization_target: f32,
    pub quality: StreamingQuality,
    pub prefer_audio_versions: bool,
    pub autoplay_radio: bool,
    pub resume_on_open: bool,
    pub trim_silence: bool,
    pub output_device: Option<String>,
    #[specta(type = specta_typescript::Number)]
    pub volume: f32,
    /// Stream format preference: Opus (itag 251, better quality) or AAC.
    #[serde(default)]
    pub stream_format: StreamFormat,
    /// Playback speed 0.5–2.0 (by resampling: pitch follows).
    #[serde(default = "one")]
    #[specta(type = specta_typescript::Number)]
    pub speed: f32,
    /// Tallest video in video mode (360–1080 px).
    #[serde(default = "video_height")]
    pub video_max_height: u32,
    /// Private session: what plays doesn't count (history, stats, mixes,
    /// Last.fm/ListenBrainz, Discord, friends).
    #[serde(default)]
    pub private_session: bool,
}

fn video_height() -> u32 {
    720
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum StreamFormat {
    /// Opus when YouTube offers it (almost always), else AAC.
    #[default]
    Opus,
    Aac,
}

/// 10-band equalizer (31 Hz … 16 kHz), gains in dB (±12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EqualizerSettings {
    pub enabled: bool,
    /// Preset id from the interface, or "custom".
    pub preset: String,
    #[specta(type = Vec<specta_typescript::Number>)]
    pub bands: Vec<f32>,
    #[specta(type = specta_typescript::Number)]
    pub preamp: f32,
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "flat".into(),
            bands: vec![0.0; 10],
            preamp: 0.0,
        }
    }
}

impl EqualizerSettings {
    /// Exactly 10 bands, whatever was stored.
    pub fn band_array(&self) -> [f32; 10] {
        let mut out = [0.0; 10];
        for (o, b) in out.iter_mut().zip(&self.bands) {
            *o = *b;
        }
        out
    }
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            crossfade_secs: 0,
            gapless: true,
            normalization: Normalization::Off,
            normalization_target: -14.0,
            quality: StreamingQuality::Auto,
            prefer_audio_versions: true,
            autoplay_radio: true,
            resume_on_open: true,
            trim_silence: false,
            output_device: None,
            volume: 0.8,
            stream_format: StreamFormat::Aac,
            speed: 1.0,
            video_max_height: 720,
            private_session: false,
        }
    }
}

/// Former choice of a single "base platform". Kept so older settings still
/// load; Spotify is now mirrored whenever it is connected and the views
/// follow [`LibrarySource`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum BasePlatform {
    /// Only Sonora (no mirror).
    #[default]
    Sonora,
    Spotify,
    Ytm,
}

/// Connected services. Only names and public keys live here; secrets
/// (Last.fm secret and session, ListenBrainz token) are in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AccountSettings {
    /// Send listens to the connected scrobbling services.
    pub scrobbling: bool,
    pub lastfm_api_key: String,
    /// Set when Last.fm is connected.
    pub lastfm_user: Option<String>,
    /// Set when ListenBrainz is connected.
    pub listenbrainz_user: Option<String>,
    /// YouTube Music account name while signed in.
    pub ytm_user: Option<String>,
    /// Client ID of the user's own Spotify app (developer dashboard).
    #[serde(default)]
    pub spotify_client_id: String,
    /// Spotify account name while connected.
    #[serde(default)]
    pub spotify_user: Option<String>,
    /// Connected through the web player session (no developer app, no
    /// Premium) rather than the OAuth app.
    #[serde(default)]
    pub spotify_web: bool,
    /// OAuth client of the user's own Google Cloud project (desktop app).
    #[serde(default)]
    pub youtube_client_id: String,
    /// The YouTube Data API is connected (tokens in the keychain).
    #[serde(default)]
    pub youtube_connected: bool,
    /// Show what is playing in Discord (Rich Presence).
    #[serde(default)]
    pub discord_presence: bool,
    /// Application ID of the user's own Discord app (not a secret).
    #[serde(default)]
    pub discord_app_id: String,
    /// AcoustID application key (free; identifies the app, not the user).
    #[serde(default)]
    pub acoustid_key: String,
    /// The platform mirrored both ways.
    #[serde(default)]
    pub base_platform: BasePlatform,
}

impl Default for AccountSettings {
    fn default() -> Self {
        Self {
            scrobbling: true,
            lastfm_api_key: String::new(),
            lastfm_user: None,
            listenbrainz_user: None,
            ytm_user: None,
            spotify_client_id: String::new(),
            spotify_user: None,
            spotify_web: false,
            youtube_client_id: String::new(),
            youtube_connected: false,
            discord_presence: false,
            discord_app_id: String::new(),
            acoustid_key: String::new(),
            base_platform: BasePlatform::Sonora,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SegmentSettings {
    pub sponsorblock: bool,
    pub categories: Vec<String>,
    pub notify_on_skip: bool,
}

impl Default for SegmentSettings {
    fn default() -> Self {
        Self {
            sponsorblock: true,
            categories: vec!["music_offtopic".into()],
            notify_on_skip: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum DownloadFormat {
    #[default]
    M4a,
    Opus,
    Mp3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DownloadSettings {
    /// Destination folder; `None` means the platform music folder.
    pub folder: Option<String>,
    pub format: DownloadFormat,
    pub quality: StreamingQuality,
    pub concurrent: u8,
    pub embed_cover: bool,
    pub embed_lyrics: bool,
    pub save_lrc: bool,
    pub filename_template: String,
    pub keep_playlists_synced: bool,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            folder: None,
            format: DownloadFormat::M4a,
            quality: StreamingQuality::High,
            concurrent: 3,
            embed_cover: true,
            embed_lyrics: true,
            save_lrc: false,
            filename_template: "{artist}/{album}/{track:02} - {title}".into(),
            keep_playlists_synced: true,
        }
    }
}

/// Keyboard shortcuts: the default table lives in the UI; this stores the
/// user's changes (action id → accelerator such as `"Ctrl+Shift+Q"`, or `""`
/// to disable it) and whether system-wide shortcuts are on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
pub struct ShortcutSettings {
    pub overrides: std::collections::BTreeMap<String, String>,
    /// Global (system-wide) shortcuts; media keys work regardless.
    pub global_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StorageSettings {
    pub audio_cache_limit_mb: u32,
    pub image_cache_limit_mb: u32,
    pub offline_mode: bool,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            audio_cache_limit_mb: 2048,
            image_cache_limit_mb: 300,
            offline_mode: false,
        }
    }
}

/// What the library views show (docs/specs/base-platform.md, "Library
/// sources"): everything, or only what is on one platform. New likes,
/// saves and playlists go where the view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySource {
    /// Sonora, YouTube Music and Spotify together.
    #[default]
    All,
    Ytm,
    Spotify,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LibrarySettings {
    pub local_folders: Vec<String>,
    #[serde(default)]
    pub source: LibrarySource,
    /// "Discover Weekly" comes from the base platform (Spotify's own) when
    /// it has one; otherwise, and when off, Sonora makes its own.
    #[serde(default = "yes")]
    pub weekly_from_base: bool,
    /// A system notification when a followed artist releases something.
    #[serde(default = "yes")]
    pub notify_releases: bool,
    /// Where "Discover Weekly" comes from (T5.27).
    #[serde(default)]
    pub weekly_source: WeeklySource,
}

/// Source of the weekly discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "lowercase")]
pub enum WeeklySource {
    /// The base platform: Spotify when connected, else YouTube Music, else Sonora.
    #[default]
    Auto,
    Spotify,
    Ytm,
    Sonora,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            local_folders: Vec::new(),
            source: LibrarySource::default(),
            weekly_from_base: true,
            notify_releases: true,
            weekly_source: WeeklySource::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
pub struct RegionSettings {
    /// YouTube Music country (`gl`); `None` follows the system region.
    pub country: Option<String>,
    /// Content language (`hl`); `None` follows the interface language.
    pub content_language: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_neo_theme() {
        assert_eq!(Settings::default().appearance.theme, "neo");
    }

    #[test]
    fn patch_reports_only_changed_sections() {
        let mut s = Settings::default();
        let mut appearance = s.appearance.clone();
        appearance.theme = "brutal".into();
        let changed = s.apply(SettingsPatch {
            appearance: Some(appearance),
            playback: Some(PlaybackSettings::default()),
            ..Default::default()
        });
        assert_eq!(changed, vec!["appearance"]);
        assert_eq!(s.appearance.theme, "brutal");
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s = Settings::from_sections([(
            "appearance".to_owned(),
            serde_json::json!({ "theme": "ma" }),
        )]);
        assert_eq!(s.appearance.theme, "ma");
        assert_eq!(s.appearance.ui_scale, 100);
        assert!(s.playback.gapless);
    }

    #[test]
    fn invalid_section_keeps_defaults() {
        let s = Settings::from_sections([
            (
                "playback".to_owned(),
                serde_json::json!({ "gapless": "yes" }),
            ),
            (
                "storage".to_owned(),
                serde_json::json!({ "offline_mode": true }),
            ),
            ("unknown".to_owned(), serde_json::json!(1)),
        ]);
        assert!(s.playback.gapless);
        assert!(s.storage.offline_mode);
    }

    #[test]
    fn sections_roundtrip() {
        let mut s = Settings::default();
        s.appearance.theme = "swiss".into();
        s.playback.volume = 0.5;
        assert_eq!(Settings::from_sections(s.to_sections()), s);
    }
}
