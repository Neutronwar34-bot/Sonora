//! End-to-end checks against the real network: `cargo test -p sonora-resolver -- --ignored`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use serde_json::Value;
use sonora_common::stream::ResolveRoute;
use sonora_resolver::ytdlp::YtDlp;
use sonora_resolver::{AudioPrefs, Resolver};

fn ids_from(fixture: &str, n: usize) -> Vec<String> {
    let path = format!(
        "{}/../../tests/fixtures/ytm/{fixture}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let mut ids: Vec<String> = text
        .match_indices("\"videoId\": \"")
        .map(|(i, m)| text[i + m.len()..i + m.len() + 11].to_owned())
        .collect();
    ids.dedup();
    ids.truncate(n);
    ids
}

fn player_clients() -> Vec<Value> {
    let cfg: Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    cfg["player"].as_array().unwrap().clone()
}

async fn assert_downloadable(http: &reqwest::Client, s: &sonora_common::stream::ResolvedStream) {
    let mut req = http.get(&s.url).header("Range", "bytes=0-65535");
    for (k, v) in &s.headers {
        req = req.header(k, v);
    }
    let res = req.send().await.unwrap();
    assert_eq!(
        res.status().as_u16(),
        206,
        "range request failed for {}",
        s.url
    );
}

#[tokio::test]
#[ignore = "needs network"]
async fn resolves_ten_varied_videos_via_fast_path() {
    let http = sonora_common::http::build().unwrap();
    let resolver = Resolver::new(http.clone(), &player_clients(), None, None);
    let mut ids = ids_from("search_songs", 5);
    ids.extend(ids_from("search_videos", 5));
    assert_eq!(ids.len(), 10);
    for id in &ids {
        let started = std::time::Instant::now();
        let s = resolver
            .resolve(id, &AudioPrefs::default())
            .await
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        println!(
            "{id}: {:?} itag {:?} in {:?}",
            s.via,
            s.itag,
            started.elapsed()
        );
        assert!(matches!(s.via, ResolveRoute::Innertube(_)));
        assert_downloadable(&http, &s).await;
    }
    // Second resolution comes from the in-memory cache.
    let s = resolver
        .resolve(&ids[0], &AudioPrefs::default())
        .await
        .unwrap();
    assert_eq!(s.via, ResolveRoute::Cache);
}

#[tokio::test]
#[ignore = "needs network; downloads yt-dlp (~18 MB) into target/"]
async fn fallback_to_ytdlp_when_fast_path_fails() {
    let http = sonora_common::http::build().unwrap();
    let bin_dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("yt-dlp");
    let ytdlp = Arc::new(YtDlp::new(&bin_dir, http.clone()));
    ytdlp
        .ensure_fresh(sonora_resolver::ytdlp::UPDATE_EVERY)
        .await
        .unwrap();
    assert!(ytdlp.status().installed);
    assert!(ytdlp.status().version.is_some());

    let resolver = Resolver::new(http.clone(), &player_clients(), None, Some(ytdlp));
    resolver.set_force_fallback(true);
    let id = &ids_from("search_songs", 1)[0];
    let s = resolver.resolve(id, &AudioPrefs::default()).await.unwrap();
    assert_eq!(s.via, ResolveRoute::YtDlp);
    assert_downloadable(&http, &s).await;
    assert!(
        resolver
            .routes()
            .iter()
            .any(|r| r.route == "yt-dlp" && r.successes == 1)
    );
}
