-- Imported local files: modification time, so unchanged files aren't read again.
ALTER TABLE tracks ADD COLUMN local_mtime INTEGER;
CREATE INDEX idx_tracks_local_path ON tracks(local_path) WHERE local_path IS NOT NULL;
