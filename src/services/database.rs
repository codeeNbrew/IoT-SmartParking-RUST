use std::path::{Path, PathBuf};

use sqlx::SqlitePool;
use sqlx::migrate::MigrateError;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

const APP_DIR: &str = "ParkirRFID";
const DATABASE_FILE: &str = "parkir.db";
const MAX_CONNECTIONS: u32 = 5;

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("cannot create data directory: {0}")]
    Directory(#[from] std::io::Error),
    #[error("cannot open database: {0}")]
    Connect(#[from] sqlx::Error),
    #[error("migration failed: {0}")]
    Migrate(#[from] MigrateError),
}

pub async fn open(path: &Path) -> Result<SqlitePool, DatabaseError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect_with(options)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}

// Folder instalasi di Program Files tidak bisa ditulis, jadi database disimpan di data user.
pub fn default_path() -> PathBuf {
    data_dir().join(APP_DIR).join(DATABASE_FILE)
}

fn data_dir() -> PathBuf {
    let from_env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    from_env("LOCALAPPDATA")
        .or_else(|| from_env("XDG_DATA_HOME"))
        .or_else(|| from_env("HOME").map(|home| home.join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn creates_file_and_runs_migrations() {
        let dir = std::env::temp_dir().join(format!("parkir-test-{}", std::process::id()));
        let path = dir.join(DATABASE_FILE);
        let pool = open(&path).await.expect("open database");
        let gates: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gates")
            .fetch_one(&pool)
            .await
            .expect("count gates");
        pool.close().await;
        std::fs::remove_dir_all(&dir).expect("remove test directory");
        assert_eq!(gates, 2);
    }
}
