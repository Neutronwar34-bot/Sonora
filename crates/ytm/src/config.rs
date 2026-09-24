//! Innertube client configuration, loaded from `resources/innertube-clients.json`
//! so it can be updated without recompiling.

use std::path::Path;

use serde::Deserialize;

use crate::{Error, Result};

/// The bundled configuration, used when no override file exists.
pub const BUNDLED: &str = include_str!("../../../resources/innertube-clients.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicClient {
    pub client_name: String,
    pub client_version: String,
    pub user_agent: String,
    pub api_base: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClientsFile {
    pub updated: String,
    pub music: MusicClient,
    /// Player clients used by the stream resolver (kept as raw JSON here).
    #[serde(default)]
    pub player: Vec<serde_json::Value>,
}

impl ClientsFile {
    pub fn parse(json: &str) -> Result<Self> {
        serde_json::from_str(json).map_err(|e| Error::Config(e.to_string()))
    }

    pub fn bundled() -> Result<Self> {
        Self::parse(BUNDLED)
    }

    /// Loads `override_path` when it exists and parses, otherwise the bundled copy.
    pub fn load(override_path: &Path) -> Result<Self> {
        match std::fs::read_to_string(override_path) {
            Ok(json) => Self::parse(&json).or_else(|e| {
                tracing::warn!(path = %override_path.display(), "invalid clients override: {e}");
                Self::bundled()
            }),
            Err(_) => Self::bundled(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_config_parses() {
        let cfg = ClientsFile::bundled().unwrap();
        assert_eq!(cfg.music.client_name, "WEB_REMIX");
        assert!(cfg.music.api_base.ends_with('/'));
    }

    #[test]
    fn broken_override_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("clients.json");
        std::fs::write(&p, "{ nope").unwrap();
        assert_eq!(
            ClientsFile::load(&p).unwrap().music.client_name,
            "WEB_REMIX"
        );
    }
}
