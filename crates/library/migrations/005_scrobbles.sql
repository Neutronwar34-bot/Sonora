-- Listens waiting to be sent to a scrobbling service (sent in batches when
-- there's network; docs/specs/integrations.md).
CREATE TABLE scrobble_queue (
  id         INTEGER PRIMARY KEY,
  service    TEXT NOT NULL,      -- 'lastfm' | 'listenbrainz'
  payload    TEXT NOT NULL,      -- JSON listen
  created_at INTEGER NOT NULL,
  attempts   INTEGER NOT NULL DEFAULT 0,
  last_error TEXT
);
CREATE INDEX idx_scrobble_queue_service ON scrobble_queue(service, id);
