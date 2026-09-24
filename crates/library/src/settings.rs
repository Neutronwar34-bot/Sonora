//! Settings persistence: one row per section in the `settings` table.

use rusqlite::Connection;
use serde_json::Value;
use sonora_common::settings::Settings;

use crate::Result;

/// Loads settings, merging stored sections over the defaults. Rows with
/// unreadable JSON are skipped (and logged) instead of failing startup.
pub fn load(conn: &Connection) -> Result<Settings> {
    let mut stmt = conn.prepare_cached("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut sections = Vec::new();
    for row in rows {
        let (key, raw) = row?;
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => sections.push((key, v)),
            Err(e) => tracing::warn!(key, "ignoring unreadable settings section: {e}"),
        }
    }
    Ok(Settings::from_sections(sections))
}

/// Stores the given sections of `settings` (all of them when `only` is empty).
pub fn save(conn: &mut Connection, settings: &Settings, only: &[&str]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        for (key, value) in settings.to_sections() {
            if only.is_empty() || only.contains(&key.as_str()) {
                stmt.execute((key, serde_json::to_string(&value)?))?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn settings_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sonora.db");
        let mut expected = Settings::default();
        expected.appearance.theme = "brutal".into();
        expected.playback.volume = 0.42;
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(db.read(load).unwrap(), Settings::default());
            let s = expected.clone();
            db.write_blocking(move |c| save(c, &s, &[])).unwrap();
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(db.read(load).unwrap(), expected);
    }

    #[test]
    fn saves_only_requested_sections() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let mut s = Settings::default();
        s.appearance.theme = "ma".into();
        s.storage.offline_mode = true;
        db.write_blocking(move |c| save(c, &s, &["appearance"]))
            .unwrap();
        let loaded = db.read(load).unwrap();
        assert_eq!(loaded.appearance.theme, "ma");
        assert!(!loaded.storage.offline_mode);
    }

    #[test]
    fn corrupt_rows_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            c.execute(
                "INSERT INTO settings (key, value) VALUES ('appearance', '{not json')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(db.read(load).unwrap(), Settings::default());
    }
}
