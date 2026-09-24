//! Wiring for the YouTube Music catalog: client construction, locale from
//! settings/system, and a cache adapter that works before the DB is open.

use std::path::Path;
use std::sync::Arc;

use sonora_common::cache::{CacheEntry, KvCache};
use sonora_common::settings::Settings;
use sonora_library::api_cache::ApiCache;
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

/// Builds the catalog client. `clients_override` is `<app_data>/innertube-clients.json`.
pub fn build(clients_override: Option<&Path>, db: watch::Receiver<DbState>) -> Option<Ytm> {
    let clients = match clients_override {
        Some(p) => ClientsFile::load(p),
        None => ClientsFile::bundled(),
    };
    let clients = clients
        .inspect_err(|e| tracing::error!("innertube config: {e}"))
        .ok()?;
    let http = sonora_common::http::shared()
        .inspect_err(|e| tracing::error!("http client: {e}"))
        .ok()?
        .clone();
    let client = InnertubeClient::new(http, clients.music, locale_for(&Settings::default()));
    Some(Ytm::new(client, Some(Arc::new(DbKvCache::new(db)))))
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
