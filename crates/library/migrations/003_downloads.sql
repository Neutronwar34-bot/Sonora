-- Download jobs know where the track goes (number and album artist come from
-- the album page) and which collection queued them.
ALTER TABLE downloads ADD COLUMN track_no INTEGER;
ALTER TABLE downloads ADD COLUMN album_artist TEXT;
ALTER TABLE downloads ADD COLUMN collection TEXT;   -- 'album:<id>' | 'playlist:<id>' | NULL
CREATE INDEX idx_downloads_status ON downloads(status, id);
CREATE INDEX idx_downloads_track ON downloads(track_id);
-- Local playlists that keep new items downloaded ("mantener sincronizada").
ALTER TABLE playlists ADD COLUMN keep_downloaded INTEGER NOT NULL DEFAULT 0;
