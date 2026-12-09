use sqlx::SqliteExecutor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "UPPERCASE")]
pub enum GateType {
    In,
    Out,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Gate {
    pub gate_id: i64,
    pub gate_name: String,
    pub gate_sn: String,
    pub device_sn: String,
    pub gate_type: GateType,
    pub is_active: bool,
}

pub async fn find_active_by_sn(
    executor: impl SqliteExecutor<'_>,
    gate_sn: &str,
) -> Result<Option<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates WHERE gate_sn = ? AND is_active = 1")
        .bind(gate_sn)
        .fetch_optional(executor)
        .await
}

pub async fn find_by_id(
    executor: impl SqliteExecutor<'_>,
    gate_id: i64,
) -> Result<Option<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates WHERE gate_id = ?")
        .bind(gate_id)
        .fetch_optional(executor)
        .await
}

pub async fn list_all(executor: impl SqliteExecutor<'_>) -> Result<Vec<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates ORDER BY gate_id")
        .fetch_all(executor)
        .await
}

pub async fn has_active_out_gate(executor: impl SqliteExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM gates WHERE gate_type = 'OUT' AND is_active = 1)",
    )
    .fetch_one(executor)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;

    #[tokio::test]
    async fn finds_seeded_active_gate() {
        let pool = memory_pool().await;
        let gate = find_active_by_sn(&pool, "GATE-IN-01")
            .await
            .expect("query gate")
            .expect("gate exists");
        assert_eq!(gate.gate_type, GateType::In);
        assert_eq!(gate.device_sn, "ESP-01");
    }

    #[tokio::test]
    async fn ignores_inactive_gate() {
        let pool = memory_pool().await;
        let gate = find_active_by_sn(&pool, "GATE-OUT-01")
            .await
            .expect("query gate");
        assert!(gate.is_none());
    }

    #[tokio::test]
    async fn seeded_out_gate_is_inactive() {
        let pool = memory_pool().await;
        assert!(!has_active_out_gate(&pool).await.expect("query gates"));
    }
}
