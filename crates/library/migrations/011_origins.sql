-- Where library items come from (docs/specs/base-platform.md, "Library
-- sources"): Sonora itself, YouTube Music or Spotify. An item can come from
-- several; a like, saved album or followed artist exists while it has at
-- least one origin. For playlists the rows are the platforms a Sonora
-- playlist should also live on (the remote ids say where it already is).
-- kind: 'like' (track id) | 'album' | 'artist' | 'playlist' (local id).
CREATE TABLE library_origins (
  kind   TEXT NOT NULL,
  id     TEXT NOT NULL,
  origin TEXT NOT NULL,              -- 'sonora' | 'ytm' | 'spotify'
  PRIMARY KEY (kind, id, origin)
) WITHOUT ROWID;
CREATE INDEX idx_library_origins_origin ON library_origins(kind, origin);

-- What the library already has was made or imported in Sonora; the YouTube
-- Music sync marks its own likes on its next run.
INSERT OR IGNORE INTO library_origins (kind, id, origin)
  SELECT 'like', id, 'sonora' FROM tracks WHERE liked_at IS NOT NULL;
INSERT OR IGNORE INTO library_origins (kind, id, origin)
  SELECT 'album', id, 'sonora' FROM albums WHERE saved_at IS NOT NULL;
INSERT OR IGNORE INTO library_origins (kind, id, origin)
  SELECT 'artist', id, 'sonora' FROM artists WHERE followed_at IS NOT NULL;

-- The Spotify mirror now merges only what comes from Spotify: start it from
-- an empty base, which never deletes anything on either side.
DELETE FROM mirror_state;
