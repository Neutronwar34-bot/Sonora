-- Playlist sync with other services (docs/specs/sync.md, "Trabajos").
-- Providers: 'ytm' (YouTube Music with the user's session), 'youtube'
-- (YouTube Data API), 'spotify'; local tracks are 'sonora'.

-- One import or export of one playlist. Resumable: the state and counters
-- are written as the job advances.
CREATE TABLE sync_jobs (
  id          INTEGER PRIMARY KEY,
  direction   TEXT NOT NULL,              -- 'import' | 'export'
  provider    TEXT NOT NULL,              -- the other side
  source_id   TEXT NOT NULL,              -- playlist on the source side
  source_name TEXT NOT NULL,
  target_id   TEXT,                       -- playlist on the target side, once it exists
  state       TEXT NOT NULL,              -- 'reading' | 'matching' | 'review' | 'writing' | 'paused' | 'done' | 'failed' | 'cancelled'
  only_auto   INTEGER NOT NULL DEFAULT 0, -- skip the review, keep automatic matches only
  total       INTEGER NOT NULL DEFAULT 0,
  matched     INTEGER NOT NULL DEFAULT 0,
  review      INTEGER NOT NULL DEFAULT 0,
  not_found   INTEGER NOT NULL DEFAULT 0,
  written     INTEGER NOT NULL DEFAULT 0,
  error       TEXT,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_sync_jobs_state ON sync_jobs(state);

-- The tracks of a job, in source order.
CREATE TABLE sync_job_items (
  job_id     INTEGER NOT NULL REFERENCES sync_jobs(id) ON DELETE CASCADE,
  position   INTEGER NOT NULL,
  source     TEXT NOT NULL,               -- source track (JSON)
  state      TEXT NOT NULL,               -- 'pending' | 'auto' | 'review' | 'chosen' | 'not_found' | 'skipped' | 'written'
  candidates TEXT,                        -- best candidates with scores (JSON), for the review screen
  chosen_id  TEXT,                        -- track id on the target side
  score      REAL,
  PRIMARY KEY (job_id, position)
);

-- Decisions reused by later syncs: what a source track became on a target
-- provider. `target_id` NULL means "no match, skip it".
CREATE TABLE sync_matches (
  source_provider TEXT NOT NULL,
  source_id       TEXT NOT NULL,
  target_provider TEXT NOT NULL,
  target_id       TEXT,
  score           REAL,
  manual          INTEGER NOT NULL,       -- 1 = chosen by the user
  decided_at      INTEGER NOT NULL,
  PRIMARY KEY (source_provider, source_id, target_provider)
);
