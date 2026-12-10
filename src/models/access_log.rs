use sqlx::SqliteExecutor;

use super::gate::GateType;
use super::member::DenyReason;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "UPPERCASE")]
pub enum AccessSource {
    Scan,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "UPPERCASE")]
pub enum AccessResult {
    Granted,
    Denied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "UPPERCASE")]
pub enum GateStatus {
    Pending,
    Opened,
    Passed,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateEvent {
    Opened,
    Passed,
    Timeout,
}

#[allow(dead_code)]
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AccessLog {
    pub log_id: i64,
    pub gate_id: i64,
    pub card_id: Option<String>,
    pub member_id: Option<i64>,
    pub user_id: Option<i64>,
    pub source: AccessSource,
    pub result: AccessResult,
    pub reason: Option<DenyReason>,
    pub gate_status: Option<GateStatus>,
    pub scanned_at: String,
    pub passed_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewAccessLog {
    pub gate_id: i64,
    pub card_id: Option<String>,
    pub member_id: Option<i64>,
    pub user_id: Option<i64>,
    pub source: AccessSource,
    pub result: AccessResult,
    pub reason: Option<DenyReason>,
    pub scanned_at: String,
}

impl NewAccessLog {
    fn initial_gate_status(&self) -> Option<GateStatus> {
        (self.result == AccessResult::Granted).then_some(GateStatus::Pending)
    }
}

pub fn next_gate_status(current: Option<GateStatus>, event: GateEvent) -> Option<GateStatus> {
    let current = current?;
    match (current, event) {
        (GateStatus::Pending, GateEvent::Opened) => Some(GateStatus::Opened),
        (GateStatus::Passed, GateEvent::Passed) => None,
        (_, GateEvent::Passed) => Some(GateStatus::Passed),
        (GateStatus::Pending | GateStatus::Opened, GateEvent::Timeout) => Some(GateStatus::Timeout),
        _ => None,
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LogEntry {
    pub gate_name: String,
    pub card_id: Option<String>,
    pub member_name: Option<String>,
    pub source: AccessSource,
    pub result: AccessResult,
    pub reason: Option<DenyReason>,
    pub gate_status: Option<GateStatus>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GateActivity {
    pub scanned_at: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ScanDetail {
    pub gate_name: String,
    pub gate_type: GateType,
    pub card_id: Option<String>,
    pub result: AccessResult,
    pub reason: Option<DenyReason>,
    pub gate_status: Option<GateStatus>,
    pub scanned_at: String,
    pub member_id: Option<i64>,
    pub member_name: Option<String>,
    pub plate_number: Option<String>,
    pub phone: Option<String>,
    pub expired_at: Option<String>,
    pub member_active: Option<bool>,
    pub anti_passback: Option<bool>,
}

pub async fn latest_for_gate(
    executor: impl SqliteExecutor<'_>,
    gate_id: i64,
) -> Result<Option<GateActivity>, sqlx::Error> {
    sqlx::query_as(
        "SELECT scanned_at FROM access_logs
         WHERE gate_id = ? ORDER BY log_id DESC LIMIT 1",
    )
    .bind(gate_id)
    .fetch_optional(executor)
    .await
}

pub async fn latest_scan(
    executor: impl SqliteExecutor<'_>,
) -> Result<Option<ScanDetail>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.gate_name, g.gate_type, l.card_id, l.result, l.reason, l.gate_status, l.scanned_at,
                l.member_id, m.name AS member_name, m.plate_number, m.phone, m.expired_at,
                m.is_active AS member_active, m.anti_passback
         FROM access_logs l
         JOIN gates g ON g.gate_id = l.gate_id
         LEFT JOIN members m ON m.member_id = l.member_id
         WHERE l.source = 'SCAN'
         ORDER BY l.log_id DESC
         LIMIT 1",
    )
    .fetch_optional(executor)
    .await
}

pub async fn count_denied(
    executor: impl SqliteExecutor<'_>,
    from: &str,
    until: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM access_logs
         WHERE result = 'DENIED' AND scanned_at >= ? AND scanned_at < ?",
    )
    .bind(from)
    .bind(until)
    .fetch_one(executor)
    .await
}

pub async fn list_recent(
    executor: impl SqliteExecutor<'_>,
    limit: i64,
) -> Result<Vec<LogEntry>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.gate_name, l.card_id, m.name AS member_name, l.source, l.result,
                l.reason, l.gate_status, l.scanned_at
         FROM access_logs l
         JOIN gates g ON g.gate_id = l.gate_id
         LEFT JOIN members m ON m.member_id = l.member_id
         ORDER BY l.log_id DESC
         LIMIT ?",
    )
    .bind(limit)
    .fetch_all(executor)
    .await
}

pub async fn insert(
    executor: impl SqliteExecutor<'_>,
    log: &NewAccessLog,
) -> Result<i64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO access_logs (gate_id, card_id, member_id, user_id, source, result,
                                  reason, gate_status, scanned_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(log.gate_id)
    .bind(&log.card_id)
    .bind(log.member_id)
    .bind(log.user_id)
    .bind(log.source)
    .bind(log.result)
    .bind(log.reason)
    .bind(log.initial_gate_status())
    .bind(&log.scanned_at)
    .execute(executor)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn find_by_id(
    executor: impl SqliteExecutor<'_>,
    log_id: i64,
) -> Result<Option<AccessLog>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM access_logs WHERE log_id = ?")
        .bind(log_id)
        .fetch_optional(executor)
        .await
}

pub async fn update_gate_status(
    executor: impl SqliteExecutor<'_>,
    log_id: i64,
    status: GateStatus,
    passed_at: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE access_logs SET gate_status = ?, passed_at = ? WHERE log_id = ?")
        .bind(status)
        .bind(passed_at)
        .bind(log_id)
        .execute(executor)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;
    use GateEvent as E;
    use GateStatus as S;

    #[test]
    fn opened_moves_pending_to_opened() {
        assert_eq!(
            next_gate_status(Some(S::Pending), E::Opened),
            Some(S::Opened)
        );
    }

    #[test]
    fn opened_after_timeout_is_ignored() {
        assert_eq!(next_gate_status(Some(S::Timeout), E::Opened), None);
    }

    #[test]
    fn passed_overrides_timeout() {
        assert_eq!(
            next_gate_status(Some(S::Timeout), E::Passed),
            Some(S::Passed)
        );
    }

    #[test]
    fn timeout_does_not_override_passed() {
        assert_eq!(next_gate_status(Some(S::Passed), E::Timeout), None);
    }

    #[test]
    fn repeated_passed_changes_nothing() {
        assert_eq!(next_gate_status(Some(S::Passed), E::Passed), None);
    }

    #[test]
    fn denied_log_never_changes() {
        assert_eq!(next_gate_status(None, E::Passed), None);
    }

    fn denied_log() -> NewAccessLog {
        NewAccessLog {
            gate_id: 1,
            card_id: Some("FFFFFFFF".into()),
            member_id: None,
            user_id: None,
            source: AccessSource::Scan,
            result: AccessResult::Denied,
            reason: Some(DenyReason::NotRegistered),
            scanned_at: "2026-12-09T10:00:00+07:00".into(),
        }
    }

    #[tokio::test]
    async fn stores_denied_log_without_gate_status() {
        let pool = memory_pool().await;
        let id = insert(&pool, &denied_log()).await.expect("insert log");
        let log = find_by_id(&pool, id)
            .await
            .expect("query log")
            .expect("log exists");
        assert_eq!(log.reason, Some(DenyReason::NotRegistered));
        assert_eq!(log.gate_status, None);
    }

    #[tokio::test]
    async fn granted_log_starts_pending() {
        let pool = memory_pool().await;
        let log = NewAccessLog {
            result: AccessResult::Granted,
            reason: None,
            ..denied_log()
        };
        let id = insert(&pool, &log).await.expect("insert log");
        let stored = find_by_id(&pool, id)
            .await
            .expect("query log")
            .expect("log exists");
        assert_eq!(stored.gate_status, Some(GateStatus::Pending));
    }

    #[tokio::test]
    async fn lists_recent_logs_with_gate_name() {
        let pool = memory_pool().await;
        insert(&pool, &denied_log()).await.expect("insert log");
        let entries = list_recent(&pool, 10).await.expect("list logs");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].gate_name, "Gate Masuk 1");
        assert_eq!(entries[0].member_name, None);
    }

    #[tokio::test]
    async fn reports_latest_scan_and_denied_count() {
        let pool = memory_pool().await;
        insert(&pool, &denied_log()).await.expect("insert log");
        let scan = latest_scan(&pool)
            .await
            .expect("query")
            .expect("scan exists");
        assert_eq!(scan.reason, Some(DenyReason::NotRegistered));
        let activity = latest_for_gate(&pool, 1)
            .await
            .expect("query")
            .expect("activity");
        assert!(activity.scanned_at.starts_with("2026-12-09"));
        let denied = count_denied(
            &pool,
            "2026-12-09T00:00:00+07:00",
            "2026-12-10T00:00:00+07:00",
        )
        .await
        .expect("count");
        assert_eq!(denied, 1);
    }
}
