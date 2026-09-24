//! Defensive navigation over Innertube JSON. Every lookup returns `Option`;
//! nothing here panics on unexpected shapes.

use serde_json::Value;

/// One step of a JSON path: an object key or an array index.
#[derive(Debug, Clone, Copy)]
pub enum Seg<'a> {
    Key(&'a str),
    Idx(usize),
}

impl<'a> From<&'a str> for Seg<'a> {
    fn from(k: &'a str) -> Self {
        Seg::Key(k)
    }
}

impl From<usize> for Seg<'_> {
    fn from(i: usize) -> Self {
        Seg::Idx(i)
    }
}

/// Follows `path` from `value`.
pub fn nav<'v>(value: &'v Value, path: &[Seg<'_>]) -> Option<&'v Value> {
    path.iter().try_fold(value, |v, seg| match seg {
        Seg::Key(k) => v.get(*k),
        Seg::Idx(i) => v.get(*i),
    })
}

/// `nav!(json, "contents", 0, "title")` → `Option<&Value>`.
#[macro_export]
macro_rules! nav {
    ($v:expr $(, $seg:expr)* $(,)?) => {
        $crate::nav::nav($v, &[$($crate::nav::Seg::from($seg)),*])
    };
}

/// String at `path`, if present.
#[macro_export]
macro_rules! nav_str {
    ($v:expr $(, $seg:expr)* $(,)?) => {
        $crate::nav!($v $(, $seg)*).and_then(serde_json::Value::as_str)
    };
}

/// Array at `path`, or an empty slice.
pub fn arr(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Joins the `text` of every run in `{"runs": [...]}`.
pub fn runs_text(value: Option<&Value>) -> Option<String> {
    let runs = value?.get("runs")?.as_array()?;
    let text: String = runs
        .iter()
        .filter_map(|r| r.get("text")?.as_str())
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Depth-first search for the first object stored under `key`.
pub fn find_key<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find_key(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn follows_keys_and_indices() {
        let v = json!({"a": [{"b": "x"}, {"b": "y"}]});
        assert_eq!(nav_str!(&v, "a", 1, "b"), Some("y"));
        assert!(nav!(&v, "a", 5, "b").is_none());
        assert!(nav!(&v, "a", "b").is_none());
        assert!(nav!(&v, "missing").is_none());
    }

    #[test]
    fn joins_runs() {
        let v = json!({"runs": [{"text": "Hola "}, {"text": "mundo"}]});
        assert_eq!(runs_text(Some(&v)).as_deref(), Some("Hola mundo"));
        assert_eq!(runs_text(Some(&json!({}))), None);
    }

    #[test]
    fn finds_nested_key() {
        let v = json!({"x": [{"y": {"videoId": "abc"}}]});
        assert_eq!(find_key(&v, "videoId").and_then(Value::as_str), Some("abc"));
    }
}
