//! `app_state`: small key → JSON values (queue snapshot, last view...).

use rusqlite::{Connection, OptionalExtension};

use crate::Result;

pub fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM app_state WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?)
}

pub fn set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO app_state (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )?
    .execute((key, value))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn set_and_get() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        assert_eq!(db.read(|c| get(c, "queue")).unwrap(), None);
        db.write_blocking(|c| {
            set(c, "queue", "{}")?;
            set(c, "queue", "{\"a\":1}")
        })
        .unwrap();
        assert_eq!(
            db.read(|c| get(c, "queue")).unwrap().as_deref(),
            Some("{\"a\":1}")
        );
    }
}
