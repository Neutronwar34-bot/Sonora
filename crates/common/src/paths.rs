//! Application directories. They mirror Tauri's `app_data_dir`/`app_cache_dir`
//! (base dir + bundle identifier) so crates can resolve them without Tauri.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

pub const APP_IDENTIFIER: &str = "app.sonora.player";
/// Private storage of the app on Android (primary user).
#[cfg(target_os = "android")]
const ANDROID_APP_DIR: &str = "/data/user/0/app.sonora.player";
/// Shared music collection on Android.
const ANDROID_MUSIC_DIR: &str = "/storage/emulated/0/Music";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl AppPaths {
    /// Resolves the platform directories for Sonora. `SONORA_DATA_DIR`, when
    /// set, puts data and cache under that folder instead (development and
    /// portable setups).
    pub fn resolve() -> Result<Self> {
        if let Some(root) = std::env::var_os("SONORA_DATA_DIR").filter(|v| !v.is_empty()) {
            let root = PathBuf::from(root);
            return Ok(Self::from_roots(&root.join("data"), &root.join("cache")));
        }
        #[cfg(target_os = "android")]
        {
            // The app's private internal storage (no permission needed).
            let base = PathBuf::from(ANDROID_APP_DIR);
            Ok(Self {
                data: base.join("files"),
                cache: base.join("cache"),
            })
        }
        #[cfg(not(target_os = "android"))]
        {
            let data = dirs::data_dir().ok_or(Error::NoDirectory("app data"))?;
            let cache = dirs::cache_dir().ok_or(Error::NoDirectory("cache"))?;
            Ok(Self::from_roots(&data, &cache))
        }
    }

    /// Default download folder: `<Music>/Sonora`, or `<SONORA_DATA_DIR>/downloads`
    /// for development setups that keep everything in one place.
    pub fn default_downloads() -> Result<PathBuf> {
        if let Some(root) = std::env::var_os("SONORA_DATA_DIR").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(root).join("downloads"));
        }
        if cfg!(target_os = "android") {
            // Shared "Music" folder: other apps (and the user) see the songs.
            return Ok(PathBuf::from(ANDROID_MUSIC_DIR).join("Sonora"));
        }
        let music = dirs::audio_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
            .ok_or(Error::NoDirectory("music"))?;
        Ok(music.join("Sonora"))
    }

    /// Builds paths under explicit roots (used by tests and portable setups).
    pub fn from_roots(data_root: &Path, cache_root: &Path) -> Self {
        Self {
            data: data_root.join(APP_IDENTIFIER),
            cache: cache_root.join(APP_IDENTIFIER),
        }
    }

    pub fn database(&self) -> PathBuf {
        self.data.join("sonora.db")
    }

    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }

    pub fn audio_cache(&self) -> PathBuf {
        self.cache.join("audio")
    }

    pub fn image_cache(&self) -> PathBuf {
        self.cache.join("img")
    }

    /// Custom playlist covers chosen by the user.
    pub fn covers(&self) -> PathBuf {
        self.data.join("covers")
    }

    pub fn tools(&self) -> PathBuf {
        self.data.join("tools")
    }

    /// Creates every directory that must exist before the app runs.
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.data,
            &self.cache,
            &self.logs(),
            &self.audio_cache(),
            &self.image_cache(),
            &self.covers(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_live_under_identifier() {
        let tmp = tempfile::tempdir().unwrap();
        let p = AppPaths::from_roots(tmp.path(), tmp.path());
        assert!(p.database().ends_with("app.sonora.player/sonora.db"));
        p.ensure().unwrap();
        assert!(p.logs().is_dir());
        assert!(p.audio_cache().is_dir());
    }
}
