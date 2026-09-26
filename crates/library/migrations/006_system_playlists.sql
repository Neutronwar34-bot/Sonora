-- Generated playlists (daily mixes, weekly discovery, release radar): read-only
-- for the user, replaced when regenerated, hidden from the sidebar.
ALTER TABLE playlists ADD COLUMN system_kind TEXT;   -- 'daily_mix:<n>' | 'discover_weekly' | 'release_radar'
CREATE UNIQUE INDEX idx_playlists_system ON playlists(system_kind) WHERE system_kind IS NOT NULL;

-- Releases seen on followed artists' pages (release radar). `first_seen_at` 0
-- marks the baseline taken the first time an artist is checked.
CREATE TABLE artist_releases (
  artist_id     TEXT NOT NULL,
  album_id      TEXT NOT NULL,
  data          TEXT NOT NULL,       -- AlbumSummary JSON
  first_seen_at INTEGER NOT NULL,
  PRIMARY KEY (artist_id, album_id)
);
CREATE INDEX idx_artist_releases_seen ON artist_releases(first_seen_at);
-- When each artist page was last checked for releases.
ALTER TABLE artists ADD COLUMN releases_checked_at INTEGER;
