-- Indexes for the library sort orders (range queries must stay < 5 ms at 10 000 tracks).
CREATE INDEX idx_tracks_added ON tracks(added_at);
CREATE INDEX idx_tracks_title ON tracks(title COLLATE NOCASE);
CREATE INDEX idx_tracks_artist ON tracks(artist_names COLLATE NOCASE);
CREATE INDEX idx_tracks_album_title ON tracks(album_title COLLATE NOCASE);
CREATE INDEX idx_tracks_duration ON tracks(duration_ms);
CREATE INDEX idx_tracks_plays ON tracks(play_count);
-- Sidebar order and remote links.
CREATE INDEX idx_playlists_position ON playlists(position);
CREATE INDEX idx_playlists_remote_ytm ON playlists(remote_ytm_id) WHERE remote_ytm_id IS NOT NULL;
CREATE INDEX idx_albums_saved ON albums(saved_at) WHERE saved_at IS NOT NULL;
CREATE INDEX idx_artists_followed ON artists(followed_at) WHERE followed_at IS NOT NULL;
