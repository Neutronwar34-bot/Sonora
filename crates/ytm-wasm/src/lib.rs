//! The YouTube Music parsers of `sonora-ytm`, exported to WebAssembly for the
//! web version (`web/`). The browser asks Innertube through the site's own
//! proxy and hands the raw answer here, so the web and the desktop app read
//! YouTube with the same (tested) code.
//!
//! No wasm-bindgen: the module exports `alloc`, `dealloc` and `parse`. The
//! request is UTF-8 text `kind \n arg \n <innertube json>`; the answer is
//! `{"ok": <parsed>, "visitor": <visitorData?>}` or `{"err": "<message>"}`,
//! returned as `(ptr << 32) | len` of a buffer the caller frees with
//! `dealloc(ptr, len)`.

// The three exports cross the wasm boundary with raw pointers.
#![allow(unsafe_code)]

use serde::Serialize;
use serde_json::{Value, json};
use sonora_ytm::{browse, search, watch};

/// Parses `raw` (an Innertube answer) as `kind`. `arg` is the browse id for
/// artist, album and playlist, and `1` for a filtered search.
pub fn run(kind: &str, arg: &str, raw: &str) -> Value {
    // Not a parser: the desktop's default settings, so the web starts alike.
    if kind == "settings_default" {
        return match to_value(&sonora_common::settings::Settings::default()) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e }),
        };
    }
    let json: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => return json!({ "err": format!("invalid JSON: {e}") }),
    };
    let parsed = match kind {
        "search" => to_value(&search::parse_search(&json, arg == "1")),
        "search_continuation" => to_value(&search::parse_search_continuation(&json)),
        "suggestions" => to_value(&search::parse_suggestions(&json)),
        "home" => to_value(&browse::parse_home(&json)),
        "home_continuation" => to_value(&browse::parse_home_continuation(&json)),
        "artist" => to_value(&browse::parse_artist(&json, arg)),
        "discography" => to_value(&browse::parse_discography(&json)),
        "album" => to_value(&browse::parse_album(&json, arg)),
        "playlist" => to_value(&browse::parse_playlist(&json, arg)),
        "playlist_continuation" => to_value(&browse::parse_playlist_continuation(&json)),
        "watch" => to_value(&watch::parse_watch(&json)),
        "watch_continuation" => to_value(&watch::parse_watch_continuation(&json)),
        "lyrics" => to_value(&watch::parse_lyrics(&json)),
        "moods" => to_value(&browse::parse_mood_categories(&json)),
        other => Err(format!("unknown kind: {other}")),
    };
    let visitor = json
        .pointer("/responseContext/visitorData")
        .and_then(Value::as_str);
    match parsed {
        Ok(v) => json!({ "ok": v, "visitor": visitor }),
        Err(e) => json!({ "err": e }),
    }
}

fn to_value<T: Serialize>(v: &T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// Splits the request text into kind, arg and the JSON body.
pub fn run_request(text: &str) -> Value {
    let mut parts = text.splitn(3, '\n');
    let kind = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("");
    let raw = parts.next().unwrap_or("");
    run(kind.trim(), arg.trim(), raw)
}

/// Reserves `len` bytes for the caller to write the request into.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Frees a buffer from `alloc` (capacity `len`) or an answer of `parse`.
///
/// # Safety
/// `ptr` must come from `alloc(len)` or be an answer of `parse` of length
/// `len`, and be freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    // SAFETY: the caller passes back a pointer and capacity this module made.
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
}

/// Parses the request in `ptr..ptr+len` (from `alloc(len)`, freed here) and
/// returns the answer as `(ptr << 32) | len`.
///
/// # Safety
/// `ptr` must come from `alloc(len)` with `len` bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn parse(ptr: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller wrote `len` bytes into a buffer of capacity `len`.
    let input = unsafe { Vec::from_raw_parts(ptr, len, len.max(1)) };
    let answer = match std::str::from_utf8(&input) {
        Ok(text) => run_request(text),
        Err(_) => json!({ "err": "request is not UTF-8" }),
    };
    drop(input);
    let bytes = answer.to_string().into_bytes().into_boxed_slice();
    let out_len = bytes.len();
    let out_ptr = Box::into_raw(bytes) as *mut u8;
    ((out_ptr as u64) << 32) | out_len as u64
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!(
            "{}/../../tests/fixtures/ytm/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn search_fixture_parses_through_the_request_format() {
        let out = run_request(&format!("search\n1\n{}", fixture("search_songs")));
        let items = out.pointer("/ok/items").and_then(Value::as_array);
        assert!(items.is_some_and(|i| !i.is_empty()), "{out}");
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        assert!(run("search", "", "{oops").get("err").is_some());
        assert!(run("nope", "", "{}").get("err").is_some());
    }

    #[test]
    fn default_settings_are_exported() {
        let out = run("settings_default", "", "");
        assert!(out.pointer("/ok/appearance/theme").is_some(), "{out}");
    }
}
