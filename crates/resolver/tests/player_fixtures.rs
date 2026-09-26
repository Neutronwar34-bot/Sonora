//! `player` parsing over recorded responses (`node scripts/record-fixtures.mjs player`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value;
use sonora_common::stream::{Codec, ResolveRoute};
use sonora_resolver::AudioPrefs;
use sonora_resolver::innertube::{PlayerClient, PlayerFailure, parse_player};

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../../tests/fixtures/ytm/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn client() -> PlayerClient {
    let cfg: Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    serde_json::from_value(cfg["player"][0].clone()).unwrap()
}

const AAC: AudioPrefs = AudioPrefs {
    prefer_opus: false,
    low_bitrate: false,
};
const OPUS: AudioPrefs = AudioPrefs {
    prefer_opus: true,
    low_bitrate: false,
};

#[test]
fn ok_response_yields_aac_stream() {
    let s = parse_player(&fixture("player_ok"), &AAC, &client(), 0).unwrap();
    assert_eq!(s.itag, Some(140));
    assert_eq!(s.codec, Codec::Aac);
    assert!(s.url.contains("googlevideo.com"));
    assert!(s.expires_at > 1_700_000_000, "expire parsed from URL");
    assert!(s.content_length.unwrap() > 100_000);
    assert!(s.duration_ms.unwrap() > 60_000);
    assert!(s.loudness_db.is_some());
    assert_eq!(s.via, ResolveRoute::Innertube("visionos".into()));
    assert!(s.headers.iter().any(|(k, _)| k == "User-Agent"));
}

#[test]
fn opus_preference_picks_251() {
    let s = parse_player(&fixture("player_ok"), &OPUS, &client(), 0).unwrap();
    assert_eq!(s.itag, Some(251));
    assert_eq!(s.codec, Codec::Opus);
}

#[test]
fn bot_check_is_a_client_failure() {
    let e = parse_player(&fixture("player_login_required"), &AAC, &client(), 0).unwrap_err();
    assert!(matches!(e, PlayerFailure::Client(_)), "{e:?}");
}

#[test]
fn missing_video_is_a_video_failure() {
    let e = parse_player(&fixture("player_unavailable"), &AAC, &client(), 0).unwrap_err();
    assert!(matches!(e, PlayerFailure::Video(_)), "{e:?}");
}

#[test]
fn web_client_refusal_is_ambiguous() {
    let e = parse_player(&fixture("player_unplayable_web"), &AAC, &client(), 0).unwrap_err();
    assert!(matches!(e, PlayerFailure::Ambiguous(_)), "{e:?}");
}

#[test]
fn signature_cipher_is_a_client_failure() {
    let mut json = fixture("player_ok");
    for f in json["streamingData"]["adaptiveFormats"]
        .as_array_mut()
        .unwrap()
    {
        let obj = f.as_object_mut().unwrap();
        obj.remove("url");
        obj.insert(
            "signatureCipher".into(),
            "s=abc&sp=sig&url=https%3A%2F%2Fx".into(),
        );
    }
    let e = parse_player(&json, &AAC, &client(), 0).unwrap_err();
    assert_eq!(e, PlayerFailure::Client("signatureCipher".into()));
}
