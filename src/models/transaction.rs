use sqlx::{SqliteConnection, SqliteExecutor};

use super::gate::GateType;
use super::timestamp;

#[allow(dead_code)]
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Transaction {
    pub trx_id: i64,
    pub member_id: i64,
    pub in_gate_id: i64,
    pub out_gate_id: Option<i64>,
    pub in_log_id: i64,
    pub out_log_id: Option<i64>,
    pub in_time: String,
    pub out_time: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Passage<'a> {
    pub member_id: i64,
    pub gate_id: i64,
    pub gate_type: GateType,
    pub log_id: i64,
    pub time: &'a str,
}

pub async fn record_passage(
    conn: &mut SqliteConnection,
    passage: Passage<'_>,
) -> Result<(), sqlx::Error> {
    match passage.gate_type {
        GateType::In => record_entry(conn, passage).await,
        GateType::Out => record_exit(conn, passage).await,
    }
}

pub async fn cancel_passage(
    conn: &mut SqliteConnection,
    gate_type: GateType,
    log_id: i64,
) -> Result<(), sqlx::Error> {
    let sql = match gate_type {
        GateType::In => "DELETE FROM transactions WHERE in_log_id = ? AND out_time IS NULL",
        GateType::Out => {
            "UPDATE transactions SET out_gate_id = NULL, out_log_id = NULL, out_time = NULL
             WHERE out_log_id = ?"
        }
    };
    sqlx::query(sql).bind(log_id).execute(conn).await?;
    Ok(())
}

async fn record_entry(
    conn: &mut SqliteConnection,
    passage: Passage<'_>,
) -> Result<(), sqlx::Error> {
    if exists_for_in_log(&mut *conn, passage.log_id).await? {
        return Ok(());
    }
    if let Some(open) = find_open_by_member(&mut *conn, passage.member_id).await? {
        close(&mut *conn, open.trx_id, None, None, passage.time).await?;
    }
    open_session(conn, passage).await
}

async fn record_exit(conn: &mut SqliteConnection, passage: Passage<'_>) -> Result<(), sqlx::Error> {
    if exists_for_out_log(&mut *conn, passage.log_id).await? {
        return Ok(());
    }
    if let Some(open) = find_open_by_member(&mut *conn, passage.member_id).await? {
        let gate_id = Some(passage.gate_id);
        close(
            conn,
            open.trx_id,
            gate_id,
            Some(passage.log_id),
            passage.time,
        )
        .await?;
    }
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TransactionEntry {
    pub member_name: String,
    pub card_id: String,
    pub plate_number: Option<String>,
    pub in_gate_name: String,
    pub out_gate_name: Option<String>,
    pub in_time: String,
    pub out_time: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionFilter {
    #[default]
    All,
    Inside,
    Exited,
}

impl SessionFilter {
    fn code(self) -> i64 {
        match self {
            Self::All => 0,
            Self::Inside => 1,
            Self::Exited => 2,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransactionQuery {
    pub keyword: String,
    pub from: Option<String>,
    pub until: Option<String>,
    pub status: SessionFilter,
    pub limit: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PeriodSummary {
    pub total: usize,
    pub inside: usize,
    pub average_minutes: Option<i64>,
}

impl TransactionEntry {
    pub fn duration_minutes(&self, now: &str) -> Option<i64> {
        timestamp::minutes_between(&self.in_time, self.out_time.as_deref().unwrap_or(now))
    }
}

pub fn summarize(entries: &[TransactionEntry]) -> PeriodSummary {
    let closed: Vec<i64> = entries
        .iter()
        .filter_map(|entry| {
            let out_time = entry.out_time.as_deref()?;
            timestamp::minutes_between(&entry.in_time, out_time)
        })
        .collect();
    let average_minutes = i64::try_from(closed.len())
        .ok()
        .filter(|count| *count > 0)
        .map(|count| closed.iter().sum::<i64>() / count);
    PeriodSummary {
        total: entries.len(),
        inside: entries
            .iter()
            .filter(|entry| entry.out_time.is_none())
            .count(),
        average_minutes,
    }
}

pub async fn search(
    executor: impl SqliteExecutor<'_>,
    query: &TransactionQuery,
) -> Result<Vec<TransactionEntry>, sqlx::Error> {
    let pattern = format!("%{}%", query.keyword.trim());
    sqlx::query_as(
        "SELECT m.name AS member_name, m.card_id, m.plate_number,
                gi.gate_name AS in_gate_name, go.gate_name AS out_gate_name,
                t.in_time, t.out_time
         FROM transactions t
         JOIN members m ON m.member_id = t.member_id
         JOIN gates gi ON gi.gate_id = t.in_gate_id
         LEFT JOIN gates go ON go.gate_id = t.out_gate_id
         WHERE (m.name LIKE ?1 OR m.card_id LIKE ?1 OR m.plate_number LIKE ?1)
           AND (?2 IS NULL OR t.in_time >= ?2)
           AND (?3 IS NULL OR t.in_time < ?3)
           AND (?4 = 0 OR (?4 = 1 AND t.out_time IS NULL) OR (?4 = 2 AND t.out_time IS NOT NULL))
         ORDER BY t.trx_id DESC
         LIMIT ?5",
    )
    .bind(pattern)
    .bind(&query.from)
    .bind(&query.until)
    .bind(query.status.code())
    .bind(query.limit)
    .fetch_all(executor)
    .await
}

pub async fn count_open(executor: impl SqliteExecutor<'_>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE out_time IS NULL")
        .fetch_one(executor)
        .await
}

pub async fn count_entries(
    executor: impl SqliteExecutor<'_>,
    from: &str,
    until: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE in_time >= ? AND in_time < ?")
        .bind(from)
        .bind(until)
        .fetch_one(executor)
        .await
}

pub async fn count_exits(
    executor: impl SqliteExecutor<'_>,
    from: &str,
    until: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM transactions
         WHERE out_gate_id IS NOT NULL AND out_time >= ? AND out_time < ?",
    )
    .bind(from)
    .bind(until)
    .fetch_one(executor)
    .await
}

pub async fn find_open_by_member(
    executor: impl SqliteExecutor<'_>,
    member_id: i64,
) -> Result<Option<Transaction>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM transactions WHERE member_id = ? AND out_time IS NULL
         ORDER BY trx_id DESC LIMIT 1",
    )
    .bind(member_id)
    .fetch_optional(executor)
    .await
}

pub async fn has_open_session(
    executor: impl SqliteExecutor<'_>,
    member_id: i64,
) -> Result<bool, sqlx::Error> {
    Ok(find_open_by_member(executor, member_id).await?.is_some())
}

async fn exists_for_in_log(
    executor: impl SqliteExecutor<'_>,
    log_id: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM transactions WHERE in_log_id = ?)")
        .bind(log_id)
        .fetch_one(executor)
        .await
}

async fn exists_for_out_log(
    executor: impl SqliteExecutor<'_>,
    log_id: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM transactions WHERE out_log_id = ?)")
        .bind(log_id)
        .fetch_one(executor)
        .await
}

async fn open_session(
    executor: impl SqliteExecutor<'_>,
    passage: Passage<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO transactions (member_id, in_gate_id, in_log_id, in_time) VALUES (?, ?, ?, ?)",
    )
    .bind(passage.member_id)
    .bind(passage.gate_id)
    .bind(passage.log_id)
    .bind(passage.time)
    .execute(executor)
    .await?;
    Ok(())
}

async fn close(
    executor: impl SqliteExecutor<'_>,
    trx_id: i64,
    out_gate_id: Option<i64>,
    out_log_id: Option<i64>,
    out_time: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE transactions SET out_gate_id = ?, out_log_id = ?, out_time = ? WHERE trx_id = ?",
    )
    .bind(out_gate_id)
    .bind(out_log_id)
    .bind(out_time)
    .bind(trx_id)
    .execute(executor)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::access_log::{self, AccessResult, AccessSource, NewAccessLog};
    use crate::models::member::{self, MemberForm};
    use crate::models::test_support::memory_pool;
    use sqlx::SqlitePool;

    const IN_GATE: i64 = 1;
    const OUT_GATE: i64 = 2;

    async fn add_member(pool: &SqlitePool) -> i64 {
        let form = MemberForm {
            card_id: "A1B2C3D4".into(),
            name: "Budi".into(),
            phone: None,
            address: None,
            plate_number: None,
            is_active: true,
            anti_passback: true,
            active_at: "2026-01-01T00:00:00+07:00".into(),
            expired_at: None,
        };
        member::insert(pool, &form, "2026-01-01T00:00:00+07:00")
            .await
            .expect("insert member")
    }

    async fn add_log(pool: &SqlitePool, member_id: i64, gate_id: i64) -> i64 {
        let log = NewAccessLog {
            gate_id,
            card_id: Some("A1B2C3D4".into()),
            member_id: Some(member_id),
            user_id: None,
            source: AccessSource::Scan,
            result: AccessResult::Granted,
            reason: None,
            scanned_at: "2026-12-09T10:00:00+07:00".into(),
        };
        access_log::insert(pool, &log).await.expect("insert log")
    }

    fn passage(member_id: i64, gate_id: i64, gate_type: GateType, log_id: i64) -> Passage<'static> {
        Passage {
            member_id,
            gate_id,
            gate_type,
            log_id,
            time: "2026-12-09T10:00:00+07:00",
        }
    }

    async fn enter(pool: &SqlitePool, member_id: i64) -> i64 {
        let log_id = add_log(pool, member_id, IN_GATE).await;
        let mut conn = pool.acquire().await.expect("acquire connection");
        record_passage(&mut conn, passage(member_id, IN_GATE, GateType::In, log_id))
            .await
            .expect("record entry");
        log_id
    }

    async fn exit(pool: &SqlitePool, member_id: i64) -> i64 {
        let log_id = add_log(pool, member_id, OUT_GATE).await;
        let mut conn = pool.acquire().await.expect("acquire connection");
        record_passage(
            &mut conn,
            passage(member_id, OUT_GATE, GateType::Out, log_id),
        )
        .await
        .expect("record exit");
        log_id
    }

    async fn cancel(pool: &SqlitePool, gate_type: GateType, log_id: i64) {
        let mut conn = pool.acquire().await.expect("acquire connection");
        cancel_passage(&mut conn, gate_type, log_id)
            .await
            .expect("cancel passage");
    }

    async fn open_session_of(pool: &SqlitePool, member_id: i64) -> Option<Transaction> {
        find_open_by_member(pool, member_id)
            .await
            .expect("query session")
    }

    #[tokio::test]
    async fn entry_opens_session() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        let log_id = enter(&pool, member_id).await;
        let session = open_session_of(&pool, member_id)
            .await
            .expect("open session");
        assert_eq!(session.in_log_id, log_id);
    }

    #[tokio::test]
    async fn exit_closes_session() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        exit(&pool, member_id).await;
        assert!(open_session_of(&pool, member_id).await.is_none());
    }

    #[tokio::test]
    async fn second_entry_closes_previous_session() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        let second = enter(&pool, member_id).await;
        let session = open_session_of(&pool, member_id)
            .await
            .expect("open session");
        assert_eq!(session.in_log_id, second);
    }

    #[tokio::test]
    async fn cancelled_entry_removes_session() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        let log_id = enter(&pool, member_id).await;
        cancel(&pool, GateType::In, log_id).await;
        assert!(open_session_of(&pool, member_id).await.is_none());
    }

    #[tokio::test]
    async fn cancelled_exit_reopens_session() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        let log_id = exit(&pool, member_id).await;
        cancel(&pool, GateType::Out, log_id).await;
        assert!(open_session_of(&pool, member_id).await.is_some());
    }

    #[tokio::test]
    async fn recording_same_entry_twice_is_idempotent() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        let log_id = enter(&pool, member_id).await;
        {
            let mut conn = pool.acquire().await.expect("acquire connection");
            record_passage(&mut conn, passage(member_id, IN_GATE, GateType::In, log_id))
                .await
                .expect("record entry again");
        }
        let session = open_session_of(&pool, member_id)
            .await
            .expect("open session");
        assert_eq!(session.in_log_id, log_id);
    }

    #[tokio::test]
    async fn search_lists_sessions_with_names() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        let query = TransactionQuery {
            keyword: "budi".into(),
            limit: 10,
            ..TransactionQuery::default()
        };
        let entries = search(&pool, &query).await.expect("search sessions");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].in_gate_name, "Gate Masuk 1");
        assert_eq!(entries[0].out_time, None);
    }

    #[tokio::test]
    async fn filters_sessions_by_status_and_date() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        let query = |status, from: Option<&str>| TransactionQuery {
            from: from.map(str::to_owned),
            until: Some("2026-12-10T00:00:00+07:00".into()),
            status,
            limit: 10,
            ..TransactionQuery::default()
        };
        let inside = search(&pool, &query(SessionFilter::Inside, None))
            .await
            .expect("search");
        let exited = search(&pool, &query(SessionFilter::Exited, None))
            .await
            .expect("search");
        let later = query(SessionFilter::All, Some("2026-12-09T12:00:00+07:00"));
        assert_eq!(inside.len(), 1);
        assert!(exited.is_empty());
        assert!(search(&pool, &later).await.expect("search").is_empty());
    }

    #[tokio::test]
    async fn counts_daily_activity() {
        let pool = memory_pool().await;
        let member_id = add_member(&pool).await;
        enter(&pool, member_id).await;
        exit(&pool, member_id).await;
        let from = "2026-12-09T00:00:00+07:00";
        let until = "2026-12-10T00:00:00+07:00";
        assert_eq!(count_entries(&pool, from, until).await.ok(), Some(1));
        assert_eq!(count_exits(&pool, from, until).await.ok(), Some(1));
        assert_eq!(count_open(&pool).await.ok(), Some(0));
    }

    fn entry(in_time: &str, out_time: Option<&str>) -> TransactionEntry {
        TransactionEntry {
            member_name: "Budi".into(),
            card_id: "A1B2C3D4".into(),
            plate_number: None,
            in_gate_name: "Gate Masuk 1".into(),
            out_gate_name: None,
            in_time: in_time.into(),
            out_time: out_time.map(str::to_owned),
        }
    }

    #[test]
    fn summarizes_period() {
        let entries = [
            entry(
                "2026-12-10T08:00:00+07:00",
                Some("2026-12-10T09:00:00+07:00"),
            ),
            entry(
                "2026-12-10T10:00:00+07:00",
                Some("2026-12-10T13:00:00+07:00"),
            ),
            entry("2026-12-10T11:00:00+07:00", None),
        ];
        let summary = summarize(&entries);
        assert_eq!(summary.total, 3);
        assert_eq!(summary.inside, 1);
        assert_eq!(summary.average_minutes, Some(120));
    }

    #[test]
    fn open_session_duration_runs_until_now() {
        let open = entry("2026-12-10T08:00:00+07:00", None);
        assert_eq!(open.duration_minutes("2026-12-10T08:45:00+07:00"), Some(45));
    }
}
