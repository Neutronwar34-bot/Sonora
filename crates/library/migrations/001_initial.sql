CREATE TABLE artists (
  id TEXT PRIMARY KEY,              -- channelId de YTM o 'local:<hash>'
  name TEXT NOT NULL,
  thumb_url TEXT,
  followed_at INTEGER,              -- NULL = no seguido
  updated_at INTEGER NOT NULL
);

CREATE TABLE albums (
  id TEXT PRIMARY KEY,              -- browseId de YTM o 'local:<hash>'
  title TEXT NOT NULL,
  artist_names TEXT NOT NULL,       -- desnormalizado para listar rápido
  year INTEGER,
  kind TEXT,                        -- album | ep | single
  thumb_url TEXT,
  playlist_id TEXT,
  saved_at INTEGER,
  updated_at INTEGER NOT NULL
);

CREATE TABLE tracks (
  id TEXT PRIMARY KEY,              -- videoId o 'local:<hash>'
  title TEXT NOT NULL,
  artist_names TEXT NOT NULL,       -- "A, B" desnormalizado
  album_id TEXT REFERENCES albums(id),
  album_title TEXT,
  duration_ms INTEGER,
  thumb_url TEXT,
  kind TEXT NOT NULL,               -- song | video | local
  explicit INTEGER NOT NULL DEFAULT 0,
  year INTEGER,
  isrc TEXT,
  loudness_db REAL,
  liked_at INTEGER,
  local_path TEXT,                  -- archivo local importado
  download_path TEXT,               -- archivo descargado por Sonora
  play_count INTEGER NOT NULL DEFAULT 0,
  skip_count INTEGER NOT NULL DEFAULT 0,
  last_played_at INTEGER,
  added_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX idx_tracks_liked ON tracks(liked_at) WHERE liked_at IS NOT NULL;
CREATE INDEX idx_tracks_downloaded ON tracks(download_path) WHERE download_path IS NOT NULL;
CREATE INDEX idx_tracks_album ON tracks(album_id);
CREATE INDEX idx_tracks_last_played ON tracks(last_played_at);

CREATE TABLE track_artists (
  track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
  artist_id TEXT NOT NULL REFERENCES artists(id),
  position INTEGER NOT NULL,
  PRIMARY KEY (track_id, artist_id)
);
CREATE INDEX idx_track_artists_artist ON track_artists(artist_id);

CREATE TABLE playlist_folders (
  id TEXT PRIMARY KEY,              -- uuid
  name TEXT NOT NULL,
  parent_id TEXT REFERENCES playlist_folders(id) ON DELETE CASCADE,
  position REAL NOT NULL
);

CREATE TABLE playlists (
  id TEXT PRIMARY KEY,              -- uuid local
  name TEXT NOT NULL,
  description TEXT,
  cover_path TEXT,                  -- portada personalizada
  folder_id TEXT REFERENCES playlist_folders(id) ON DELETE SET NULL,
  position REAL NOT NULL,           -- orden en la barra lateral
  smart_rules TEXT,                 -- JSON; NULL = playlist normal
  remote_ytm_id TEXT,               -- vínculo tras sincronizar
  remote_spotify_id TEXT,
  pinned INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE playlist_items (
  id INTEGER PRIMARY KEY,
  playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  track_id TEXT NOT NULL REFERENCES tracks(id),
  position REAL NOT NULL,           -- índice fraccional: mover = 1 UPDATE
  added_at INTEGER NOT NULL
);
CREATE INDEX idx_playlist_items_order ON playlist_items(playlist_id, position);

CREATE TABLE plays (
  id INTEGER PRIMARY KEY,
  track_id TEXT NOT NULL REFERENCES tracks(id),
  played_at INTEGER NOT NULL,
  played_ms INTEGER NOT NULL,
  skipped INTEGER NOT NULL DEFAULT 0,
  context TEXT                      -- JSON del PlayContext
);
CREATE INDEX idx_plays_time ON plays(played_at);
CREATE INDEX idx_plays_track ON plays(track_id);

CREATE TABLE search_history (
  query TEXT PRIMARY KEY,
  last_used_at INTEGER NOT NULL,
  uses INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE api_cache (
  key TEXT PRIMARY KEY,
  value BLOB NOT NULL,              -- JSON comprimido (zstd) o bincode
  fetched_at INTEGER NOT NULL,
  ttl_s INTEGER NOT NULL
);

CREATE TABLE stream_urls (
  video_id TEXT NOT NULL,
  format TEXT NOT NULL,
  data TEXT NOT NULL,               -- JSON de ResolvedStream
  expires_at INTEGER NOT NULL,
  PRIMARY KEY (video_id, format)
);

CREATE TABLE downloads (
  id INTEGER PRIMARY KEY,
  track_id TEXT NOT NULL REFERENCES tracks(id),
  status TEXT NOT NULL,             -- queued | running | done | failed | paused
  format TEXT NOT NULL,
  progress REAL NOT NULL DEFAULT 0,
  bytes_done INTEGER NOT NULL DEFAULT 0,
  bytes_total INTEGER,
  error TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL); -- cola, última vista, etc.

CREATE VIRTUAL TABLE tracks_fts USING fts5(
  title, artist_names, album_title,
  content='tracks', content_rowid='rowid',
  tokenize='unicode61 remove_diacritics 2'
);

-- Keep tracks_fts in sync with tracks (external content table).
CREATE TRIGGER tracks_fts_ai AFTER INSERT ON tracks BEGIN
  INSERT INTO tracks_fts(rowid, title, artist_names, album_title)
  VALUES (new.rowid, new.title, new.artist_names, new.album_title);
END;
CREATE TRIGGER tracks_fts_ad AFTER DELETE ON tracks BEGIN
  INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_names, album_title)
  VALUES ('delete', old.rowid, old.title, old.artist_names, old.album_title);
END;
CREATE TRIGGER tracks_fts_au AFTER UPDATE OF title, artist_names, album_title ON tracks BEGIN
  INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_names, album_title)
  VALUES ('delete', old.rowid, old.title, old.artist_names, old.album_title);
  INSERT INTO tracks_fts(rowid, title, artist_names, album_title)
  VALUES (new.rowid, new.title, new.artist_names, new.album_title);
END;
