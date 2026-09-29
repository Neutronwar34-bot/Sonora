-- Two-way mirror with the base platform (docs/specs/base-platform.md): what
-- both sides had after the last sync, for the three-way merge.
-- kind: 'likes' | 'albums' | 'artists' (key '') or 'playlist' (key = local
-- playlist id). data: JSON owned by src-tauri/src/mirror.rs.
CREATE TABLE mirror_state (
  kind       TEXT NOT NULL,
  key        TEXT NOT NULL,
  data       TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (kind, key)
);
