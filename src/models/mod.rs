pub mod access_log;
pub mod card_id;
pub mod gate;
pub mod member;
pub mod setting;
pub mod timestamp;
pub mod transaction;
pub mod user;

#[cfg(test)]
pub(crate) mod test_support {
    use sqlx::SqlitePool;
    use sqlx::sqlite::SqlitePoolOptions;

    pub async fn memory_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("open in-memory database");
        sqlx::migrate!().run(&pool).await.expect("run migrations");
        pool
    }
}
