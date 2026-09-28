//! Sync tables (migration 008): jobs, their items and the match decisions
//! reused by later syncs. Tracks and candidates are stored as JSON strings;
//! their shape belongs to `sonora-sync`.

use rusqlite::{Connection, OptionalExtension, Row};
use sonora_common::cache::unix_now;

use crate::Result;

/// A remembered decision: what a source track became on a target provider.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredMatch {
    /// `None`: "no match, skip it".
    pub target_id: Option<String>,
    pub score: Option<f64>,
    /// Chosen by the user (automatic decisions never replace these).
    pub manual: bool,
}

pub fn find_match(
    conn: &Connection,
    source_provider: &str,
    source_id: &str,
    target_provider: &str,
) -> Result<Option<StoredMatch>> {
    let mut stmt = conn.prepare_cached(
        "SELECT target_id, score, manual FROM sync_matches
          WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3",
    )?;
    Ok(stmt
        .query_row((source_provider, source_id, target_provider), |r| {
            Ok(StoredMatch {
                target_id: r.get(0)?,
                score: r.get(1)?,
                manual: r.get::<_, i64>(2)? != 0,
            })
        })
        .optional()?)
}

/// Saves a decision. An automatic one does not replace the user's.
pub fn save_match(
    conn: &Connection,
    source_provider: &str,
    source_id: &str,
    target_provider: &str,
    decision: &StoredMatch,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO sync_matches
           (source_provider, source_id, target_provider, target_id, score, manual, decided_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(source_provider, source_id, target_provider) DO UPDATE SET
           target_id = excluded.target_id, score = excluded.score,
           manual = excluded.manual, decided_at = excluded.decided_at
         WHERE excluded.manual = 1 OR sync_matches.manual = 0",
    )?
    .execute((
        source_provider,
        source_id,
        target_provider,
        &decision.target_id,
        decision.score,
        i64::from(decision.manual),
        unix_now(),
    ))?;
    Ok(())
}

/// A sync job as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct JobRow {
    pub id: i64,
    pub direction: String,
    pub provider: String,
    pub source_id: String,
    pub source_name: String,
    pub target_id: Option<String>,
    pub state: String,
    pub only_auto: bool,
    pub total: i64,
    pub matched: i64,
    pub review: i64,
    pub not_found: i64,
    pub written: i64,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const JOB_COLUMNS: &str = "id, direction, provider, source_id, source_name, target_id, state,
  only_auto, total, matched, review, not_found, written, error, created_at, updated_at";

fn job_from_row(r: &Row<'_>) -> rusqlite::Result<JobRow> {
    Ok(JobRow {
        id: r.get(0)?,
        direction: r.get(1)?,
        provider: r.get(2)?,
        source_id: r.get(3)?,
        source_name: r.get(4)?,
        target_id: r.get(5)?,
        state: r.get(6)?,
        only_auto: r.get::<_, i64>(7)? != 0,
        total: r.get(8)?,
        matched: r.get(9)?,
        review: r.get(10)?,
        not_found: r.get(11)?,
        written: r.get(12)?,
        error: r.get(13)?,
        created_at: r.get(14)?,
        updated_at: r.get(15)?,
    })
}

/// Creates a job in state `reading`. Returns its id.
pub fn create_job(
    conn: &Connection,
    direction: &str,
    provider: &str,
    source_id: &str,
    source_name: &str,
    only_auto: bool,
) -> Result<i64> {
    let now = unix_now();
    conn.prepare_cached(
        "INSERT INTO sync_jobs (direction, provider, source_id, source_name, state, only_auto,
           created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'reading', ?5, ?6, ?6)",
    )?
    .execute((
        direction,
        provider,
        source_id,
        source_name,
        i64::from(only_auto),
        now,
    ))?;
    Ok(conn.last_insert_rowid())
}

pub fn job(conn: &Connection, id: i64) -> Result<Option<JobRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {JOB_COLUMNS} FROM sync_jobs WHERE id = ?1"
    ))?;
    Ok(stmt.query_row([id], job_from_row).optional()?)
}

/// Newest first.
pub fn jobs(conn: &Connection, limit: u32) -> Result<Vec<JobRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {JOB_COLUMNS} FROM sync_jobs ORDER BY created_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit], job_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Jobs to resume after a restart (not finished, failed or cancelled).
pub fn unfinished_jobs(conn: &Connection) -> Result<Vec<JobRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {JOB_COLUMNS} FROM sync_jobs
          WHERE state NOT IN ('done', 'failed', 'cancelled') ORDER BY id"
    ))?;
    let rows = stmt.query_map([], job_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn set_job_state(conn: &Connection, id: i64, state: &str, error: Option<&str>) -> Result<()> {
    conn.prepare_cached(
        "UPDATE sync_jobs SET state = ?2, error = ?3, updated_at = ?4 WHERE id = ?1",
    )?
    .execute((id, state, error, unix_now()))?;
    Ok(())
}

pub fn set_job_name(conn: &Connection, id: i64, name: &str) -> Result<()> {
    conn.prepare_cached("UPDATE sync_jobs SET source_name = ?2, updated_at = ?3 WHERE id = ?1")?
        .execute((id, name, unix_now()))?;
    Ok(())
}

/// Tracks still under review when the user moves on are skipped.
pub fn skip_unreviewed(conn: &Connection, id: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE sync_job_items SET state = 'skipped' WHERE job_id = ?1 AND state = 'review'",
    )?
    .execute([id])?;
    refresh_job_counts(conn, id)
}

pub fn set_job_target(conn: &Connection, id: i64, target_id: &str) -> Result<()> {
    conn.prepare_cached("UPDATE sync_jobs SET target_id = ?2, updated_at = ?3 WHERE id = ?1")?
        .execute((id, target_id, unix_now()))?;
    Ok(())
}

/// Recomputes the counters from the items.
pub fn refresh_job_counts(conn: &Connection, id: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE sync_jobs SET
           total     = (SELECT count(*) FROM sync_job_items WHERE job_id = ?1),
           matched   = (SELECT count(*) FROM sync_job_items WHERE job_id = ?1
                          AND state IN ('auto', 'chosen', 'written')),
           review    = (SELECT count(*) FROM sync_job_items WHERE job_id = ?1 AND state = 'review'),
           not_found = (SELECT count(*) FROM sync_job_items WHERE job_id = ?1 AND state = 'not_found'),
           written   = (SELECT count(*) FROM sync_job_items WHERE job_id = ?1 AND state = 'written'),
           updated_at = ?2
         WHERE id = ?1",
    )?
    .execute((id, unix_now()))?;
    Ok(())
}

/// One track of a job.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub position: i64,
    pub source: String,
    pub state: String,
    pub candidates: Option<String>,
    pub chosen_id: Option<String>,
    pub score: Option<f64>,
}

/// Adds the source tracks (JSON) as `pending` items, in order.
pub fn add_items(conn: &Connection, job_id: i64, sources: &[String]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO sync_job_items (job_id, position, source, state)
             VALUES (?1, ?2, ?3, 'pending')",
        )?;
        for (i, source) in sources.iter().enumerate() {
            stmt.execute((job_id, i as i64, source))?;
        }
    }
    tx.commit()?;
    refresh_job_counts(conn, job_id)
}

pub fn set_item(
    conn: &Connection,
    job_id: i64,
    position: i64,
    state: &str,
    candidates: Option<&str>,
    chosen_id: Option<&str>,
    score: Option<f64>,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE sync_job_items SET state = ?3, candidates = coalesce(?4, candidates),
           chosen_id = ?5, score = ?6
         WHERE job_id = ?1 AND position = ?2",
    )?
    .execute((job_id, position, state, candidates, chosen_id, score))?;
    Ok(())
}

pub fn items(conn: &Connection, job_id: i64) -> Result<Vec<ItemRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT position, source, state, candidates, chosen_id, score FROM sync_job_items
          WHERE job_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([job_id], |r| {
        Ok(ItemRow {
            position: r.get(0)?,
            source: r.get(1)?,
            state: r.get(2)?,
            candidates: r.get(3)?,
            chosen_id: r.get(4)?,
            score: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn manual_decisions_are_not_replaced_by_automatic_ones() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let auto = StoredMatch {
                target_id: Some("sp:1".into()),
                score: Some(0.93),
                manual: false,
            };
            save_match(c, "sonora", "abc", "spotify", &auto)?;
            assert_eq!(find_match(c, "sonora", "abc", "spotify")?, Some(auto));

            let mine = StoredMatch {
                target_id: Some("sp:2".into()),
                score: None,
                manual: true,
            };
            save_match(c, "sonora", "abc", "spotify", &mine)?;
            let later = StoredMatch {
                target_id: Some("sp:3".into()),
                score: Some(0.99),
                manual: false,
            };
            save_match(c, "sonora", "abc", "spotify", &later)?;
            assert_eq!(find_match(c, "sonora", "abc", "spotify")?, Some(mine));
            // "Skip it" is a decision too, and it is per target provider.
            let skip = StoredMatch {
                target_id: None,
                score: None,
                manual: true,
            };
            save_match(c, "sonora", "abc", "ytm", &skip)?;
            assert_eq!(find_match(c, "sonora", "abc", "ytm")?, Some(skip));
            assert_eq!(find_match(c, "sonora", "zzz", "ytm")?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn jobs_keep_their_items_and_counters() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let id = create_job(c, "export", "spotify", "pl-1", "Para correr", false)?;
            add_items(
                c,
                id,
                &["{\"t\":1}".into(), "{\"t\":2}".into(), "{\"t\":3}".into()],
            )?;
            set_item(c, id, 0, "auto", Some("[]"), Some("sp:1"), Some(0.95))?;
            set_item(c, id, 1, "review", Some("[1]"), None, Some(0.8))?;
            set_item(c, id, 2, "not_found", None, None, None)?;
            refresh_job_counts(c, id)?;
            set_job_state(c, id, "review", None)?;

            let job = job(c, id)?.unwrap();
            assert_eq!(
                (
                    job.total,
                    job.matched,
                    job.review,
                    job.not_found,
                    job.written
                ),
                (3, 1, 1, 1, 0)
            );
            assert_eq!(job.state, "review");
            assert_eq!(unfinished_jobs(c)?.len(), 1);

            let items = items(c, id)?;
            assert_eq!(items[1].candidates.as_deref(), Some("[1]"));
            // Choosing keeps the candidates already found.
            set_item(c, id, 1, "chosen", None, Some("sp:9"), None)?;
            assert_eq!(super::items(c, id)?[1].candidates.as_deref(), Some("[1]"));

            set_job_target(c, id, "sp-playlist")?;
            set_job_state(c, id, "done", None)?;
            assert!(unfinished_jobs(c)?.is_empty());
            assert_eq!(jobs(c, 10)?[0].target_id.as_deref(), Some("sp-playlist"));
            Ok(())
        })
        .unwrap();
    }
}
