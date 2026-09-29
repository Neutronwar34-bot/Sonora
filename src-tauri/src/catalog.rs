//! Wiring for the YouTube Music catalog and the stream resolver: construction
//! from `innertube-clients.json`, locale from settings/system, and cache
//! adapters that work before the DB is open.

use std::sync::Arc;

use sonora_common::cache::{CacheEntry, KvCache};
use sonora_common::paths::AppPaths;
use sonora_common::settings::Settings;
use sonora_common::stream::{ResolvedStream, StreamStore};
use sonora_library::api_cache::ApiCache;
use sonora_library::stream_urls::StreamUrls;
use sonora_resolver::Resolver;
use sonora_resolver::ytdlp::YtDlp;
use sonora_ytm::config::ClientsFile;
use sonora_ytm::{InnertubeClient, Locale, Ytm};
use tokio::sync::watch;

use crate::state::DbState;

/// Uses the `api_cache` table once the database is ready; before that (or if it
/// failed to open) reads miss and writes are dropped.
pub struct DbKvCache {
    db: watch::Receiver<DbState>,
}

impl DbKvCache {
    pub fn new(db: watch::Receiver<DbState>) -> Self {
        Self { db }
    }

    fn cache(&self) -> Option<ApiCache> {
        match &*self.db.borrow() {
            DbState::Ready(db) => Some(ApiCache::new(db.clone())),
            _ => None,
        }
    }
}

impl KvCache for DbKvCache {
    fn get(&self, key: &str) -> Option<CacheEntry> {
        self.cache()?.get(key)
    }

    fn put(&self, key: &str, value: Vec<u8>, ttl_s: i64) {
        if let Some(c) = self.cache() {
            c.put(key, value, ttl_s);
        }
    }
}

/// `stream_urls` once the database is ready; a no-op store before that.
pub struct DbStreamStore {
    db: watch::Receiver<DbState>,
}

impl DbStreamStore {
    fn store(&self) -> Option<StreamUrls> {
        match &*self.db.borrow() {
            DbState::Ready(db) => Some(StreamUrls::new(db.clone())),
            _ => None,
        }
    }
}

impl StreamStore for DbStreamStore {
    fn get(&self, video_id: &str, format: &str) -> Option<ResolvedStream> {
        self.store()?.get(video_id, format)
    }

    fn put(&self, video_id: &str, format: &str, stream: &ResolvedStream) {
        if let Some(s) = self.store() {
            s.put(video_id, format, stream);
        }
    }

    fn remove(&self, video_id: &str) {
        if let Some(s) = self.store() {
            s.remove(video_id);
        }
    }
}

/// Splits a BCP-47 tag like "es-MX" into (language, region).
fn split_tag(tag: &str) -> (String, Option<String>) {
    let mut parts = tag.split(['-', '_']);
    let lang = parts.next().unwrap_or("es").to_lowercase();
    let region = parts.find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()));
    (lang, region.map(str::to_uppercase))
}

/// `hl`/`gl` from the region settings, falling back to the system locale.
pub fn locale_for(settings: &Settings) -> Locale {
    let (sys_lang, sys_region) = sys_locale::get_locale()
        .as_deref()
        .map_or_else(|| ("es".to_owned(), None), split_tag);
    let hl = settings.region.content_language.clone().unwrap_or(sys_lang);
    let gl = settings
        .region
        .country
        .clone()
        .or(sys_region)
        .unwrap_or_else(|| "US".into());
    Locale { hl, gl }
}

/// Catalog client and stream resolver; `None` when their config can't load.
pub struct Catalog {
    pub ytm: Option<Ytm>,
    pub resolver: Option<Arc<Resolver>>,
}

/// Builds both from `innertube-clients.json` (`<app_data>` override or bundled copy).
pub fn build(paths: Option<&AppPaths>, db: &watch::Sender<DbState>) -> Catalog {
    let none = || Catalog {
        ytm: None,
        resolver: None,
    };
    let clients = match paths {
        Some(p) => ClientsFile::load(&p.data.join("innertube-clients.json")),
        None => ClientsFile::bundled(),
    };
    let Ok(clients) = clients.inspect_err(|e| tracing::error!("innertube config: {e}")) else {
        return none();
    };
    let Ok(http) =
        sonora_common::http::shared().inspect_err(|e| tracing::error!("http client: {e}"))
    else {
        return none();
    };
    let client = InnertubeClient::new(
        http.clone(),
        clients.music,
        locale_for(&Settings::default()),
    );
    let ytm = Ytm::new(client, Some(Arc::new(DbKvCache::new(db.subscribe()))));
    crate::ytm_account::restore(&ytm);
    // Android can't run yt-dlp (no Python binary): only the Innertube fast
    // path resolves there, trying every client before failing clearly.
    let ytdlp = paths
        .filter(|_| !cfg!(target_os = "android"))
        .map(|p| Arc::new(YtDlp::new(&p.data.join("bin"), http.clone())));
    let store: Arc<dyn StreamStore> = Arc::new(DbStreamStore { db: db.subscribe() });
    let resolver = Resolver::new(http.clone(), &clients.player, Some(store), ytdlp);
    Catalog {
        ytm: Some(ytm),
        resolver: Some(Arc::new(resolver)),
    }
}

/// Applies the locale to every Innertube consumer.
pub fn apply_locale(ytm: Option<&Ytm>, resolver: Option<&Arc<Resolver>>, settings: &Settings) {
    let locale = locale_for(settings);
    if let Some(r) = resolver {
        r.set_locale(&locale.hl, &locale.gl);
    }
    if let Some(y) = ytm {
        y.client().set_locale(locale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_locale_tags() {
        assert_eq!(split_tag("es-MX"), ("es".into(), Some("MX".into())));
        assert_eq!(split_tag("en_US"), ("en".into(), Some("US".into())));
        assert_eq!(split_tag("zh-Hans-CN"), ("zh".into(), Some("CN".into())));
        assert_eq!(split_tag("fr"), ("fr".into(), None));
    }

    #[test]
    fn settings_override_system_locale() {
        let mut s = Settings::default();
        s.region.country = Some("AR".into());
        s.region.content_language = Some("es".into());
        assert_eq!(
            locale_for(&s),
            Locale {
                hl: "es".into(),
                gl: "AR".into()
            }
        );
    }
}
