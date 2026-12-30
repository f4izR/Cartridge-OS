use crate::models::Game;
use chrono::{DateTime, SecondsFormat, Timelike, Utc};
use rusqlite::{params, Connection, Result, ToSql};
use std::path::{Path, PathBuf};

/// The game library, a single SQLite table. A connection is opened per call, so the type can be shared
/// between threads freely.
#[derive(Debug, Clone)]
pub struct GameDatabase {
    path: PathBuf,
}

impl GameDatabase {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let db = Self { path: path.into() };
        if let Some(dir) = db.path.parent() {
            secure_data_directory(dir);
        }

        let connection = db.connect()?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS Games (
                Id INTEGER PRIMARY KEY AUTOINCREMENT,
                Title TEXT NOT NULL,
                ExecutablePath TEXT NOT NULL,
                ArtworkPath TEXT,
                LaunchArgs TEXT,
                LastPlayedUtc TEXT,
                TotalPlaytimeMinutes INTEGER NOT NULL DEFAULT 0,
                HeroImagePath TEXT
            );",
        )?;

        // Databases from before these columns existed get them added once. SQLite has no
        // "ADD COLUMN IF NOT EXISTS", so check first.
        let mut existing = Vec::new();
        connection.pragma(None, "table_info", "Games", |row| {
            existing.push(row.get::<_, String>("name")?);
            Ok(())
        })?;
        for (name, definition) in [
            ("TotalPlaytimeMinutes", "INTEGER NOT NULL DEFAULT 0"),
            ("HeroImagePath", "TEXT"),
            ("CustomBackgroundPath", "TEXT"),
            ("IncludeInHomeCarousel", "INTEGER NOT NULL DEFAULT 1"),
        ] {
            if !existing.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                connection.execute_batch(&format!("ALTER TABLE Games ADD COLUMN {name} {definition};"))?;
            }
        }
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        Connection::open(&self.path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the new row's id.
    pub fn add_game(&self, game: &Game) -> Result<i64> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT INTO Games (Title, ExecutablePath, ArtworkPath, LaunchArgs, LastPlayedUtc) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                game.title,
                game.executable_path,
                game.artwork_path,
                game.launch_args,
                game.last_played_utc.map(format_timestamp)
            ],
        )?;
        Ok(connection.last_insert_rowid())
    }

    fn update(&self, id: i64, column: &'static str, value: impl ToSql) -> Result<()> {
        self.connect()?
            .execute(&format!("UPDATE Games SET {column} = ?1 WHERE Id = ?2"), params![value, id])
            .map(|_| ())
    }

    pub fn update_last_played(&self, id: i64, when: DateTime<Utc>) -> Result<()> {
        self.update(id, "LastPlayedUtc", format_timestamp(when))
    }

    pub fn update_title(&self, id: i64, title: &str) -> Result<()> {
        self.update(id, "Title", title)
    }

    pub fn update_artwork_path(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.update(id, "ArtworkPath", path)
    }

    pub fn update_hero_image_path(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.update(id, "HeroImagePath", path)
    }

    pub fn update_custom_background_path(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.update(id, "CustomBackgroundPath", path)
    }

    pub fn update_include_in_home_carousel(&self, id: i64, include: bool) -> Result<()> {
        self.update(id, "IncludeInHomeCarousel", include as i64)
    }

    pub fn add_playtime(&self, id: i64, minutes: i64) -> Result<()> {
        if minutes <= 0 {
            return Ok(());
        }
        self.connect()?
            .execute(
                "UPDATE Games SET TotalPlaytimeMinutes = TotalPlaytimeMinutes + ?1 WHERE Id = ?2",
                params![minutes, id],
            )
            .map(|_| ())
    }

    pub fn delete_game(&self, id: i64) -> Result<()> {
        self.connect()?.execute("DELETE FROM Games WHERE Id = ?1", params![id]).map(|_| ())
    }

    pub fn all_games(&self) -> Result<Vec<Game>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT Id, Title, ExecutablePath, ArtworkPath, LaunchArgs, LastPlayedUtc, TotalPlaytimeMinutes,
                    HeroImagePath, CustomBackgroundPath, IncludeInHomeCarousel
             FROM Games ORDER BY Title",
        )?;
        let games = statement.query_map([], |row| {
            Ok(Game {
                id: row.get(0)?,
                title: row.get(1)?,
                executable_path: row.get(2)?,
                artwork_path: row.get(3)?,
                launch_args: row.get(4)?,
                last_played_utc: row.get::<_, Option<String>>(5)?.as_deref().and_then(parse_timestamp),
                total_playtime_minutes: row.get(6)?,
                hero_image_path: row.get(7)?,
                custom_background_path: row.get(8)?,
                include_in_home_carousel: row.get::<_, i64>(9)? != 0,
            })
        })?;
        games.collect()
    }

    pub fn game_count(&self) -> Result<i64> {
        self.connect()?.query_row("SELECT COUNT(*) FROM Games", [], |row| row.get(0))
    }
}

/// .NET's round-trip format: seven fractional digits and a trailing Z.
fn format_timestamp(when: DateTime<Utc>) -> String {
    format!("{}.{:07}Z", when.format("%Y-%m-%dT%H:%M:%S"), when.nanosecond() % 1_000_000_000 / 100)
}

fn parse_timestamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .or_else(|_| DateTime::parse_from_rfc3339(&format!("{text}Z")))
        .map(|t| t.with_timezone(&Utc))
        .ok()
}

/// The folder also holds settings, artwork and logs, so it is locked to the current user before
/// anything is written there. Best effort: a non-NTFS volume just stays as it was.
fn secure_data_directory(dir: &Path) {
    if dir.as_os_str().is_empty() || std::fs::create_dir_all(dir).is_err() {
        return;
    }
    // Only ever tighten our own folder, not whatever directory a caller happened to put a database in.
    if dir == crate::paths::data_dir() {
        let _ = crate::winutil::restrict_directory_to_current_user(dir);
    }
}

/// Exposed for logs that want a compact UTC stamp.
pub fn iso_seconds(when: DateTime<Utc>) -> String {
    when.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn temp_db() -> (tempfile::TempDir, GameDatabase) {
        let dir = tempfile::tempdir().unwrap();
        let db = GameDatabase::open(dir.path().join("games.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn stores_and_updates_games() {
        let (_dir, db) = temp_db();
        let zelda = db.add_game(&Game::new("Zelda", "z.exe")).unwrap();
        let portal = db.add_game(&Game::new("Portal", "steam://rungameid/400")).unwrap();

        let when = Utc.with_ymd_and_hms(2026, 9, 10, 19, 53, 40).unwrap() + chrono::Duration::nanoseconds(123_456_700);
        db.update_last_played(portal, when).unwrap();
        db.add_playtime(portal, 5).unwrap();
        db.add_playtime(portal, 7).unwrap();
        db.add_playtime(portal, -3).unwrap();
        db.update_include_in_home_carousel(portal, false).unwrap();
        db.update_custom_background_path(portal, Some("bg.png")).unwrap();
        db.update_title(zelda, "Aardvark").unwrap();

        let games = db.all_games().unwrap();
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Aardvark", "Portal"]);
        assert!(games[0].include_in_home_carousel);
        let game = &games[1];
        assert_eq!(game.last_played_utc, Some(when));
        assert_eq!(game.total_playtime_minutes, 12);
        assert_eq!(game.custom_background_path.as_deref(), Some("bg.png"));
        assert!(!game.include_in_home_carousel);
        assert_eq!(game.steam_app_id(), Some("400"));

        db.delete_game(portal).unwrap();
        assert_eq!(db.game_count().unwrap(), 1);
    }

    #[test]
    fn timestamps_match_the_dotnet_format() {
        let when = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        assert_eq!(format_timestamp(when), "2026-01-02T03:04:05.0000000Z");
        assert_eq!(parse_timestamp("2026-01-02T03:04:05.0000000Z"), Some(when));
        assert_eq!(parse_timestamp("2026-01-02T05:04:05.0000000+02:00"), Some(when));
        assert_eq!(parse_timestamp("garbage"), None);
    }

    #[test]
    fn upgrades_an_old_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("games.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE Games (Id INTEGER PRIMARY KEY AUTOINCREMENT, Title TEXT NOT NULL,
                 ExecutablePath TEXT NOT NULL, ArtworkPath TEXT, LaunchArgs TEXT, LastPlayedUtc TEXT);
                 INSERT INTO Games (Title, ExecutablePath) VALUES ('Old', 'old.exe');",
            )
            .unwrap();
        let games = GameDatabase::open(&path).unwrap().all_games().unwrap();
        assert_eq!(games.len(), 1);
        assert!(games[0].include_in_home_carousel);
        assert_eq!(games[0].total_playtime_minutes, 0);
        GameDatabase::open(&path).unwrap(); // a second open finds the columns already there
    }
}
