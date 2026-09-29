-- Sonora cloud (docs/specs/cloud.md): a local playlist linked to its copy
-- in the cloud, and who owns it there (NULL: this account).
ALTER TABLE playlists ADD COLUMN cloud_id TEXT;
ALTER TABLE playlists ADD COLUMN cloud_owner TEXT;
-- The owner's name, for playlists shared with this account.
ALTER TABLE playlists ADD COLUMN cloud_owner_name TEXT;
CREATE UNIQUE INDEX idx_playlists_cloud ON playlists(cloud_id) WHERE cloud_id IS NOT NULL;
