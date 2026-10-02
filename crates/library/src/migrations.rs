use rusqlite_migration::{M, Migrations};

/// All schema migrations, in order. Never edit a released migration; add a new one.
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(include_str!("../migrations/001_initial.sql")),
        M::up(include_str!("../migrations/002_sort_indexes.sql")),
        M::up(include_str!("../migrations/003_downloads.sql")),
        M::up(include_str!("../migrations/004_lyrics.sql")),
        M::up(include_str!("../migrations/005_scrobbles.sql")),
        M::up(include_str!("../migrations/006_system_playlists.sql")),
        M::up(include_str!("../migrations/007_local_files.sql")),
        M::up(include_str!("../migrations/008_sync.sql")),
        M::up(include_str!("../migrations/009_mirror.sql")),
        M::up(include_str!("../migrations/010_cloud.sql")),
        M::up(include_str!("../migrations/011_origins.sql")),
        M::up(include_str!("../migrations/012_artist_tags.sql")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        migrations().validate().unwrap();
    }
}
