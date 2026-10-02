-- Genres of artists (T5.9/T5.10): MusicBrainz tags, fetched once per artist
-- in the background and refreshed after months. They drive "For you",
-- the order of genres in Explore and Sonora's genre mixes.
CREATE TABLE artist_tags (
  artist_id  TEXT PRIMARY KEY,       -- id from plays/library (or 'name:<lowercase>')
  name       TEXT NOT NULL,
  tags       TEXT NOT NULL,          -- JSON [[tag, count], ...]; [] = none found
  fetched_at INTEGER NOT NULL
) WITHOUT ROWID;
