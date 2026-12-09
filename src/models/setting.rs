use chrono::{FixedOffset, Offset, Utc};
use sqlx::SqliteExecutor;

pub const TIMEZONE_OFFSET: &str = "timezone_offset";
pub const MQTT_PORT: &str = "mqtt_port";
pub const ENROLL_TIMEOUT: &str = "enroll_timeout";

const DEFAULT_OFFSET_SECONDS: i32 = 7 * 3600;
const DEFAULT_MQTT_PORT: u16 = 1883;
const DEFAULT_ENROLL_TIMEOUT_SECS: u32 = 30;

pub async fn get(
    executor: impl SqliteExecutor<'_>,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(executor)
        .await
}

pub async fn set(
    executor: impl SqliteExecutor<'_>,
    key: &str,
    value: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn timezone_offset(
    executor: impl SqliteExecutor<'_>,
) -> Result<FixedOffset, sqlx::Error> {
    let value = get(executor, TIMEZONE_OFFSET).await?;
    Ok(value
        .as_deref()
        .and_then(parse_offset)
        .unwrap_or_else(default_offset))
}

pub async fn mqtt_port(executor: impl SqliteExecutor<'_>) -> Result<u16, sqlx::Error> {
    let value = get(executor, MQTT_PORT).await?;
    Ok(parse_or(value.as_deref(), DEFAULT_MQTT_PORT))
}

pub async fn enroll_timeout_secs(executor: impl SqliteExecutor<'_>) -> Result<u32, sqlx::Error> {
    let value = get(executor, ENROLL_TIMEOUT).await?;
    Ok(parse_or(value.as_deref(), DEFAULT_ENROLL_TIMEOUT_SECS))
}

pub fn parse_offset(text: &str) -> Option<FixedOffset> {
    text.trim().parse().ok()
}

fn default_offset() -> FixedOffset {
    FixedOffset::east_opt(DEFAULT_OFFSET_SECONDS).unwrap_or_else(|| Utc.fix())
}

fn parse_or<T: std::str::FromStr>(value: Option<&str>, default: T) -> T {
    value
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;

    #[test]
    fn parses_positive_offset() {
        assert_eq!(parse_offset("+07:00"), FixedOffset::east_opt(7 * 3600));
    }

    #[test]
    fn rejects_invalid_offset() {
        assert_eq!(parse_offset("Asia/Jakarta"), None);
    }

    #[tokio::test]
    async fn reads_seeded_values() {
        let pool = memory_pool().await;
        assert_eq!(
            timezone_offset(&pool).await.ok(),
            FixedOffset::east_opt(7 * 3600)
        );
        assert_eq!(mqtt_port(&pool).await.ok(), Some(1883));
        assert_eq!(enroll_timeout_secs(&pool).await.ok(), Some(30));
    }

    #[tokio::test]
    async fn set_overwrites_existing_value() {
        let pool = memory_pool().await;
        set(&pool, MQTT_PORT, "1884").await.expect("update setting");
        assert_eq!(mqtt_port(&pool).await.ok(), Some(1884));
    }
}
