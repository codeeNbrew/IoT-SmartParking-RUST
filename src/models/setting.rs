use chrono::{FixedOffset, Offset, Utc};
use sqlx::{SqliteExecutor, SqlitePool};

pub const TIMEZONE_OFFSET: &str = "timezone_offset";
pub const MQTT_HOST: &str = "mqtt_host";
pub const MQTT_PORT: &str = "mqtt_port";
pub const ENROLL_TIMEOUT: &str = "enroll_timeout";

const DEFAULT_OFFSET_SECONDS: i32 = 7 * 3600;
const DEFAULT_MQTT_PORT: u16 = 1883;
const DEFAULT_ENROLL_TIMEOUT_SECS: u32 = 30;
const ENROLL_TIMEOUT_RANGE: std::ops::RangeInclusive<u32> = 5..=300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub timezone_offset: FixedOffset,
    pub mqtt_host: Option<String>,
    pub mqtt_port: u16,
    pub enroll_timeout_secs: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsInput {
    pub timezone_offset: String,
    pub mqtt_host: String,
    pub mqtt_port: String,
    pub enroll_timeout: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("Offset zona waktu harus berformat +07:00")]
    Offset,
    #[error("Host MQTT ditulis tanpa tcp://, port, atau spasi, misalnya broker.mqtt.cool")]
    Host,
    #[error("Port MQTT harus angka 1-65535")]
    Port,
    #[error("Timeout daftar harus 5-300 detik")]
    EnrollTimeout,
}

impl SettingsInput {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            timezone_offset: settings.timezone_offset.to_string(),
            mqtt_host: settings.mqtt_host.clone().unwrap_or_default(),
            mqtt_port: settings.mqtt_port.to_string(),
            enroll_timeout: settings.enroll_timeout_secs.to_string(),
        }
    }

    pub fn parse(&self) -> Result<Settings, SettingsError> {
        let timezone_offset = parse_offset(&self.timezone_offset).ok_or(SettingsError::Offset)?;
        let mqtt_host = parse_host(&self.mqtt_host)?;
        let mqtt_port = self
            .mqtt_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or(SettingsError::Port)?;
        let enroll_timeout_secs = self
            .enroll_timeout
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|secs| ENROLL_TIMEOUT_RANGE.contains(secs))
            .ok_or(SettingsError::EnrollTimeout)?;
        Ok(Settings {
            timezone_offset,
            mqtt_host,
            mqtt_port,
            enroll_timeout_secs,
        })
    }
}

pub async fn load(pool: &SqlitePool) -> Result<Settings, sqlx::Error> {
    Ok(Settings {
        timezone_offset: timezone_offset(pool).await?,
        mqtt_host: mqtt_host(pool).await?,
        mqtt_port: mqtt_port(pool).await?,
        enroll_timeout_secs: enroll_timeout_secs(pool).await?,
    })
}

pub async fn save(pool: &SqlitePool, settings: &Settings) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    set(
        &mut *tx,
        TIMEZONE_OFFSET,
        &settings.timezone_offset.to_string(),
    )
    .await?;
    let host = settings.mqtt_host.as_deref().unwrap_or_default();
    set(&mut *tx, MQTT_HOST, host).await?;
    set(&mut *tx, MQTT_PORT, &settings.mqtt_port.to_string()).await?;
    set(
        &mut *tx,
        ENROLL_TIMEOUT,
        &settings.enroll_timeout_secs.to_string(),
    )
    .await?;
    tx.commit().await
}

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

pub async fn mqtt_host(executor: impl SqliteExecutor<'_>) -> Result<Option<String>, sqlx::Error> {
    let value = get(executor, MQTT_HOST).await?;
    Ok(value
        .as_deref()
        .and_then(|host| parse_host(host).ok().flatten()))
}

pub async fn mqtt_port(executor: impl SqliteExecutor<'_>) -> Result<u16, sqlx::Error> {
    let value = get(executor, MQTT_PORT).await?;
    Ok(parse_or(value.as_deref(), DEFAULT_MQTT_PORT))
}

pub async fn enroll_timeout_secs(executor: impl SqliteExecutor<'_>) -> Result<u32, sqlx::Error> {
    let value = get(executor, ENROLL_TIMEOUT).await?;
    Ok(parse_or(value.as_deref(), DEFAULT_ENROLL_TIMEOUT_SECS))
}

fn parse_host(text: &str) -> Result<Option<String>, SettingsError> {
    let host = text.trim();
    if host.is_empty() {
        return Ok(None);
    }
    let valid = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if valid {
        Ok(Some(host.to_owned()))
    } else {
        Err(SettingsError::Host)
    }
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

    fn settings_input(offset: &str, port: &str, timeout: &str) -> SettingsInput {
        SettingsInput {
            timezone_offset: offset.into(),
            mqtt_host: "broker.mqtt.cool".into(),
            mqtt_port: port.into(),
            enroll_timeout: timeout.into(),
        }
    }

    #[test]
    fn parses_valid_settings_input() {
        let settings = settings_input("+08:00", "1884", "45")
            .parse()
            .expect("valid input");
        assert_eq!(settings.mqtt_port, 1884);
        assert_eq!(
            SettingsInput::from_settings(&settings).timezone_offset,
            "+08:00"
        );
    }

    #[test]
    fn rejects_invalid_settings_input() {
        assert_eq!(
            settings_input("WIB", "1883", "30").parse(),
            Err(SettingsError::Offset)
        );
        assert_eq!(
            settings_input("+07:00", "0", "30").parse(),
            Err(SettingsError::Port)
        );
        assert_eq!(
            settings_input("+07:00", "1883", "2").parse(),
            Err(SettingsError::EnrollTimeout)
        );
    }

    #[tokio::test]
    async fn saves_and_loads_settings() {
        let pool = memory_pool().await;
        let settings = settings_input("+08:00", "1884", "45")
            .parse()
            .expect("valid input");
        save(&pool, &settings).await.expect("save settings");
        assert_eq!(load(&pool).await.expect("load settings"), settings);
    }

    #[test]
    fn empty_host_means_embedded_broker() {
        let input = SettingsInput {
            mqtt_host: "  ".into(),
            ..settings_input("+07:00", "1883", "30")
        };
        assert_eq!(input.parse().expect("valid input").mqtt_host, None);
    }

    #[test]
    fn rejects_host_with_scheme_or_port() {
        for host in [
            "tcp://broker.mqtt.cool",
            "broker.mqtt.cool:1883",
            "broker mqtt",
        ] {
            let input = SettingsInput {
                mqtt_host: host.into(),
                ..settings_input("+07:00", "1883", "30")
            };
            assert_eq!(input.parse(), Err(SettingsError::Host));
        }
    }

    #[tokio::test]
    async fn seeded_host_is_public_broker() {
        let pool = memory_pool().await;
        assert_eq!(
            mqtt_host(&pool).await.expect("load host").as_deref(),
            Some("broker.mqtt.cool")
        );
    }
}
