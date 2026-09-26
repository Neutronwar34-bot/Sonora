//! Smart playlists (docs/specs/playlists-export.md): JSON rules over the
//! library, translated to SQL with bound parameters (never text concatenation).

use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use sonora_common::cache::unix_now;
use specta::Type;

use crate::search::{TRACK_COLUMNS, track_from_row};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Artist,
    Album,
    Year,
    DurationMs,
    PlayCount,
    SkipCount,
    Liked,
    Downloaded,
    Kind,
    AddedAt,
    LastPlayedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Is,
    IsNot,
    Contains,
    NotContains,
    StartsWith,
    Gt,
    Lt,
    Between,
    InLastDays,
    NotInLastDays,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum RuleValue {
    Bool(bool),
    Number(f64),
    Range([f64; 2]),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    pub value: RuleValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SmartSort {
    pub field: Field,
    #[serde(default)]
    pub dir: SortDir,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Default)]
pub struct SmartRules {
    #[serde(rename = "match", default)]
    pub match_mode: MatchMode,
    pub rules: Vec<Rule>,
    pub sort: Option<SmartSort>,
    pub limit: Option<u32>,
}

/// What kind of value a field holds (decides the allowed operators).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Number,
    Bool,
    Date,
}

impl Field {
    pub fn kind(self) -> FieldType {
        match self {
            Self::Title | Self::Artist | Self::Album | Self::Kind => FieldType::Text,
            Self::Year | Self::DurationMs | Self::PlayCount | Self::SkipCount => FieldType::Number,
            Self::Liked | Self::Downloaded => FieldType::Bool,
            Self::AddedAt | Self::LastPlayedAt => FieldType::Date,
        }
    }

    fn sql(self) -> &'static str {
        match self {
            Self::Title => "t.title",
            Self::Artist => "t.artist_names",
            Self::Album => "coalesce(t.album_title, '')",
            Self::Year => "t.year",
            Self::DurationMs => "t.duration_ms",
            Self::PlayCount => {
                "(SELECT count(*) FROM plays p WHERE p.track_id = t.id AND p.skipped = 0)"
            }
            Self::SkipCount => {
                "(SELECT count(*) FROM plays p WHERE p.track_id = t.id AND p.skipped = 1)"
            }
            Self::Liked => "(t.liked_at IS NOT NULL)",
            Self::Downloaded => "(t.download_path IS NOT NULL)",
            Self::Kind => "t.kind",
            Self::AddedAt => "t.added_at",
            Self::LastPlayedAt => "(SELECT max(p.played_at) FROM plays p WHERE p.track_id = t.id)",
        }
    }
}

fn bad(rule: &Rule) -> Error {
    Error::Other(format!(
        "rule {:?} {:?} doesn't take {:?}",
        rule.field, rule.op, rule.value
    ))
}

fn like_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// One rule as a SQL condition plus its parameters.
fn condition(rule: &Rule, now: i64, params: &mut Vec<SqlValue>) -> Result<String> {
    let col = rule.field.sql();
    let kind = rule.field.kind();
    use FieldType as T;
    use Op::*;
    use RuleValue as V;
    let sql = match (kind, rule.op, &rule.value) {
        (T::Text, Is | IsNot, V::Text(s)) => {
            params.push(SqlValue::Text(s.clone()));
            let op = if rule.op == Is { "=" } else { "<>" };
            format!("{col} {op} ? COLLATE NOCASE")
        }
        (T::Text, Contains | NotContains | StartsWith, V::Text(s)) => {
            let pattern = match rule.op {
                StartsWith => format!("{}%", like_escape(s)),
                _ => format!("%{}%", like_escape(s)),
            };
            params.push(SqlValue::Text(pattern));
            let not = if rule.op == NotContains { "NOT " } else { "" };
            format!("{col} {not}LIKE ? ESCAPE '\\'")
        }
        (T::Number, Is | IsNot | Gt | Lt, V::Number(n)) => {
            params.push(SqlValue::Real(*n));
            let op = match rule.op {
                Is => "=",
                IsNot => "<>",
                Gt => ">",
                _ => "<",
            };
            format!("coalesce({col}, 0) {op} ?")
        }
        (T::Number, Between, V::Range([a, b])) => {
            params.push(SqlValue::Real(a.min(*b)));
            params.push(SqlValue::Real(a.max(*b)));
            format!("coalesce({col}, 0) BETWEEN ? AND ?")
        }
        (T::Bool, Is | IsNot, V::Bool(v)) => {
            let want = *v == (rule.op == Is);
            format!("{col} = {}", i32::from(want))
        }
        (T::Date, InLastDays | NotInLastDays, V::Number(days)) => {
            params.push(SqlValue::Integer(now - (days.max(0.0) * 86_400.0) as i64));
            if rule.op == InLastDays {
                format!("coalesce({col}, 0) >= ?")
            } else {
                format!("coalesce({col}, 0) < ?")
            }
        }
        _ => return Err(bad(rule)),
    };
    Ok(sql)
}

/// `WHERE …` for the rules (empty rules match everything).
fn where_clause(rules: &SmartRules, now: i64) -> Result<(String, Vec<SqlValue>)> {
    let mut params = Vec::new();
    let parts = rules
        .rules
        .iter()
        .map(|r| condition(r, now, &mut params))
        .collect::<Result<Vec<_>>>()?;
    if parts.is_empty() {
        return Ok((String::new(), params));
    }
    let joiner = match rules.match_mode {
        MatchMode::All => " AND ",
        MatchMode::Any => " OR ",
    };
    Ok((format!("WHERE ({})", parts.join(joiner)), params))
}

fn order_by(rules: &SmartRules) -> String {
    match &rules.sort {
        Some(s) => {
            let dir = match s.dir {
                SortDir::Asc => "ASC",
                SortDir::Desc => "DESC",
            };
            format!("ORDER BY {} {dir}, t.added_at DESC, t.id", s.field.sql())
        }
        None => "ORDER BY t.added_at DESC, t.id".to_owned(),
    }
}

/// Checks that every rule makes sense (field, operator and value agree).
pub fn validate(rules: &SmartRules) -> Result<()> {
    where_clause(rules, 0).map(drop)
}

/// Matching tracks `offset..offset+limit`, honoring the rules' own limit.
pub fn tracks(
    conn: &Connection,
    rules: &SmartRules,
    offset: u32,
    limit: u32,
) -> Result<Vec<Track>> {
    let (w, mut params) = where_clause(rules, unix_now())?;
    let cap = rules.limit.unwrap_or(u32::MAX);
    if offset >= cap {
        return Ok(Vec::new());
    }
    let limit = limit.min(cap - offset).min(1000);
    params.push(SqlValue::Integer(i64::from(limit)));
    params.push(SqlValue::Integer(i64::from(offset)));
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM tracks t {w} {} LIMIT ? OFFSET ?",
        order_by(rules)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params), track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// How many tracks match (at most the rules' limit), and their total duration.
pub fn summary(conn: &Connection, rules: &SmartRules) -> Result<(u32, u64)> {
    let (w, mut params) = where_clause(rules, unix_now())?;
    let limit = rules.limit.map_or(-1, i64::from);
    params.push(SqlValue::Integer(limit));
    let sql = format!(
        "SELECT count(*), coalesce(sum(d), 0) FROM
           (SELECT t.duration_ms AS d FROM tracks t {w} {} LIMIT ?)",
        order_by(rules)
    );
    let (n, ms): (i64, i64) = conn
        .prepare(&sql)?
        .query_row(rusqlite::params_from_iter(params), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    Ok((n as u32, ms as u64))
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;
    use crate::Database;
    use crate::tracks::{Play, record_play, upsert_tracks};

    fn track(id: &str, artist: &str, secs: u64) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Song {id}"),
            artists: vec![ArtistRef {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration_ms: Some(secs * 1000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: Some(2000),
        }
    }

    fn rule(field: Field, op: Op, value: RuleValue) -> Rule {
        Rule { field, op, value }
    }

    fn ids(v: Vec<Track>) -> Vec<String> {
        v.into_iter().map(|t| t.video_id).collect()
    }

    #[test]
    fn rules_filter_sort_and_limit() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            upsert_tracks(
                c,
                &[
                    track("a", "Radiohead", 300),
                    track("b", "Radiohead", 200),
                    track("c", "Muse", 250),
                ],
            )?;
            crate::likes::set_liked(c, &track("c", "Muse", 250), true)?;
            let a = track("a", "Radiohead", 300);
            let b = track("b", "Radiohead", 200);
            for (t, skipped) in [(&a, false), (&a, false), (&b, true)] {
                record_play(
                    c,
                    &Play {
                        track: t.clone(),
                        played_ms: 60_000,
                        skipped,
                        context: None,
                        played_at: unix_now(),
                    },
                )?;
            }
            Ok(())
        })
        .unwrap();
        let run = |r: SmartRules| db.read(move |c| tracks(c, &r, 0, 100)).unwrap();

        let radiohead_long = SmartRules {
            rules: vec![
                rule(Field::Artist, Op::Contains, RuleValue::Text("radio".into())),
                rule(Field::DurationMs, Op::Gt, RuleValue::Number(240_000.0)),
            ],
            ..SmartRules::default()
        };
        assert_eq!(ids(run(radiohead_long)), ["a"]);

        let any = SmartRules {
            match_mode: MatchMode::Any,
            rules: vec![
                rule(Field::Liked, Op::Is, RuleValue::Bool(true)),
                rule(Field::SkipCount, Op::Gt, RuleValue::Number(0.0)),
            ],
            sort: Some(SmartSort {
                field: Field::DurationMs,
                dir: SortDir::Desc,
            }),
            limit: None,
        };
        assert_eq!(ids(run(any)), ["c", "b"]);

        let most_played = SmartRules {
            rules: vec![rule(
                Field::AddedAt,
                Op::InLastDays,
                RuleValue::Number(30.0),
            )],
            sort: Some(SmartSort {
                field: Field::PlayCount,
                dir: SortDir::Desc,
            }),
            limit: Some(2),
            ..SmartRules::default()
        };
        let r2 = most_played.clone();
        assert_eq!(ids(run(most_played)).len(), 2);
        assert_eq!(ids(run(r2.clone()))[0], "a");
        let (n, ms) = db.read(move |c| summary(c, &r2)).unwrap();
        assert_eq!(n, 2);
        assert!(ms > 0);

        // Wildcards in text are literal; bad combinations are rejected.
        let pct = SmartRules {
            rules: vec![rule(
                Field::Title,
                Op::Contains,
                RuleValue::Text("%".into()),
            )],
            ..SmartRules::default()
        };
        assert!(run(pct).is_empty());
        let wrong = SmartRules {
            rules: vec![rule(
                Field::Liked,
                Op::Contains,
                RuleValue::Text("x".into()),
            )],
            ..SmartRules::default()
        };
        assert!(validate(&wrong).is_err());
    }

    #[test]
    fn json_matches_the_spec_format() {
        let json = r#"{
          "match": "all",
          "rules": [
            { "field": "artist", "op": "contains", "value": "radiohead" },
            { "field": "duration_ms", "op": "gt", "value": 240000 },
            { "field": "liked", "op": "is", "value": true },
            { "field": "year", "op": "between", "value": [1990, 1999] },
            { "field": "added_at", "op": "in_last_days", "value": 30 }
          ],
          "sort": { "field": "last_played_at", "dir": "asc" },
          "limit": 100
        }"#;
        let r: SmartRules = serde_json::from_str(json).unwrap();
        assert_eq!(r.rules.len(), 5);
        assert_eq!(r.rules[3].value, RuleValue::Range([1990.0, 1999.0]));
        assert!(validate(&r).is_ok());
        let back: SmartRules = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
