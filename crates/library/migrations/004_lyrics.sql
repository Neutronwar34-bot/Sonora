-- Lyrics cache (docs/specs/integrations.md). One row per track, found or not:
-- source 'none' remembers a miss so we don't ask again too soon. The user's
-- offset lives here too and survives refreshes of the text.
CREATE TABLE lyrics (
  track_id   TEXT PRIMARY KEY,
  source     TEXT NOT NULL,              -- 'lrclib' | 'ytm' | 'file' | 'none'
  synced     TEXT,                       -- LRC
  plain      TEXT,
  credit     TEXT,                       -- e.g. "Source: LyricFind"
  fetched_at INTEGER NOT NULL,
  offset_ms  INTEGER NOT NULL DEFAULT 0
);
